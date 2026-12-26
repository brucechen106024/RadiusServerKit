//! Password check for general mode, with a per-source lockout that nginx cannot provide.
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const USER: &str = "admin";
const TRIES: u32 = 5;
const LOCK: Duration = Duration::from_secs(15 * 60);
/// Bounds the table: at most this many sources, each name at most `NAME` characters.
const SOURCES: usize = 1024;
const NAME: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Denied,
    Locked,
}

/// Failed attempts in a row and the time of the last one, by source.
type Failures = HashMap<String, (u32, Instant)>;

pub struct Guard {
    htpasswd: PathBuf,
    now: fn() -> Instant,
    failures: Mutex<Failures>,
}

impl Guard {
    pub fn new(htpasswd: PathBuf, now: fn() -> Instant) -> Self {
        Self {
            htpasswd,
            now,
            failures: Mutex::default(),
        }
    }
    /// Runs bcrypt and reads the password file, so async callers need a blocking thread.
    pub fn check(&self, authorization: Option<&str>, from: &str) -> Verdict {
        // Held to the end: otherwise parallel guesses all pass before one is counted.
        let mut failures = self.failures();
        let now = (self.now)();
        failures.retain(|_, (_, last)| now.saturating_duration_since(*last) < LOCK);
        let from: String = from.chars().take(NAME).collect();
        let count = failures.get(&from).map_or(0, |(count, _)| *count);
        if count >= TRIES {
            return Verdict::Locked;
        }
        // No credentials, or nothing to compare them with, is not a guess.
        let (Some(authorization), Some(hash)) = (authorization, self.hash()) else {
            return Verdict::Denied;
        };
        if matches(authorization, &hash) {
            failures.remove(&from);
            return Verdict::Ok;
        }
        if count == 0 && failures.len() >= SOURCES {
            // The oldest goes, a locked source only when all are locked.
            let oldest = failures
                .iter()
                .min_by_key(|(_, (count, last))| (*count >= TRIES, *last))
                .map(|(from, _)| from.clone());
            if let Some(oldest) = oldest {
                failures.remove(&oldest);
            }
        }
        failures.insert(from, (count + 1, now));
        Verdict::Denied
    }
    /// Read every time, so that a changed password applies to the next request.
    fn hash(&self) -> Option<String> {
        let text = fs::read_to_string(&self.htpasswd).ok()?;
        text.lines()
            .find_map(|line| line.strip_prefix(USER)?.strip_prefix(':'))
            // Only bcrypt is checked here; `htpasswd` without -B writes another kind.
            .filter(|hash| hash.starts_with("$2"))
            .map(str::to_owned)
    }
    fn failures(&self) -> MutexGuard<'_, Failures> {
        // The counts are valid after any panic, and refusing everyone would be worse.
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn matches(authorization: &str, hash: &str) -> bool {
    let Some((scheme, encoded)) = authorization.split_once(' ') else {
        return false;
    };
    let Ok(decoded) = STANDARD.decode(encoded.trim()) else {
        return false;
    };
    let Some(colon) = decoded.iter().position(|byte| *byte == b':') else {
        return false;
    };
    let (user, password) = (&decoded[..colon], &decoded[colon + 1..]);
    // Verified whatever the user name, so the time taken does not depend on it.
    let right = bcrypt::verify(password, hash).unwrap_or(false);
    scheme.eq_ignore_ascii_case("Basic") & (user == USER.as_bytes()) & right
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use rsk_core::testing::TempDir;
    use std::{cell::Cell, fs, sync::OnceLock, time::Duration};

    thread_local!(static ELAPSED: Cell<u64> = const { Cell::new(0) });
    fn now() -> Instant {
        static START: OnceLock<Instant> = OnceLock::new();
        *START.get_or_init(Instant::now) + Duration::from_secs(ELAPSED.get())
    }
    fn wait(seconds: u64) {
        ELAPSED.set(ELAPSED.get() + seconds);
    }
    pub(crate) fn write_password(file: &std::path::Path, password: &str) {
        let hash = bcrypt::hash_with_salt(password, 4, [7; 16])
            .unwrap()
            .format_for_version(bcrypt::Version::TwoY);
        fs::write(file, format!("admin:{hash}\n")).unwrap();
    }
    fn guard() -> (TempDir, Guard) {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("web.htpasswd");
        write_password(&file, "right:pass");
        let guard = Guard::new(file, now);
        (dir, guard)
    }
    pub(crate) fn basic(user: &str, password: &str) -> String {
        format!("Basic {}", STANDARD.encode(format!("{user}:{password}")))
    }
    fn try_as(guard: &Guard, password: &str, from: &str) -> Verdict {
        guard.check(Some(&basic("admin", password)), from)
    }
    fn fail(guard: &Guard, times: usize, from: &str) {
        for _ in 0..times {
            assert_eq!(try_as(guard, "wrong", from), Verdict::Denied);
        }
    }

    #[test]
    fn only_the_admin_with_the_right_password_gets_in() {
        let (_dir, guard) = guard();
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
        let lower = basic("admin", "right:pass").replace("Basic", "basic");
        assert_eq!(guard.check(Some(&lower), "a"), Verdict::Ok);
        for header in [
            None,
            Some(basic("admin", "wrong")),
            Some(basic("root", "right:pass")),
            Some("Basic !!!".into()),
            Some(format!("Basic {}", STANDARD.encode("no colon"))),
            Some(basic("admin", "right:pass").replace("Basic", "Bearer")),
        ] {
            let from = format!("{header:?}");
            assert_eq!(
                guard.check(header.as_deref(), &from),
                Verdict::Denied,
                "{from}"
            );
        }
    }
    #[test]
    fn a_missing_password_file_denies_and_locks_nobody() {
        let (dir, guard) = guard();
        let file = dir.path().join("web.htpasswd");
        fs::remove_file(&file).unwrap();
        for _ in 0..6 {
            assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Denied);
        }
        write_password(&file, "right:pass");
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
    }
    #[test]
    fn a_hash_that_is_not_bcrypt_locks_nobody() {
        let (dir, guard) = guard();
        let file = dir.path().join("web.htpasswd");
        fs::write(&file, "admin:$apr1$abcdefgh$0123456789012345678901\n").unwrap();
        for _ in 0..6 {
            assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Denied);
        }
        write_password(&file, "right:pass");
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
    }
    #[test]
    fn a_request_without_credentials_is_not_counted() {
        let (_dir, guard) = guard();
        for _ in 0..20 {
            assert_eq!(guard.check(None, "a"), Verdict::Denied);
        }
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
    }
    #[test]
    fn five_failures_lock_one_source_for_fifteen_minutes() {
        let (_dir, guard) = guard();
        fail(&guard, 5, "a");
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Locked);
        assert_eq!(guard.check(None, "a"), Verdict::Locked);
        assert_eq!(try_as(&guard, "right:pass", "b"), Verdict::Ok);
        wait(899);
        // Trying while locked does not push the end further away.
        assert_eq!(try_as(&guard, "wrong", "a"), Verdict::Locked);
        wait(1);
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
    }
    #[test]
    fn a_success_starts_the_count_again() {
        let (_dir, guard) = guard();
        fail(&guard, 4, "a");
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
        fail(&guard, 4, "a");
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
    }
    #[test]
    fn a_changed_password_file_applies_at_once() {
        let (dir, guard) = guard();
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Ok);
        write_password(&dir.path().join("web.htpasswd"), "new");
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Denied);
        assert_eq!(try_as(&guard, "new", "a"), Verdict::Ok);
    }
    #[test]
    fn parallel_guesses_get_no_more_than_five_tries() {
        let (_dir, guard) = guard();
        let start = std::sync::Barrier::new(32);
        let denied = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..32)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        try_as(&guard, "wrong", "a")
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|t| t.join().unwrap())
                .filter(|verdict| *verdict == Verdict::Denied)
                .count()
        });
        assert_eq!(denied, 5);
    }
    #[test]
    fn the_table_of_sources_stays_bounded_and_keeps_its_locks() {
        let (_dir, guard) = guard();
        fail(&guard, 5, "locked");
        // Now the locked source is the oldest entry.
        wait(1);
        for n in 0..SOURCES + 10 {
            assert_eq!(
                guard.check(Some("Basic !"), &n.to_string()),
                Verdict::Denied
            );
        }
        assert_eq!(guard.failures().len(), SOURCES);
        assert_eq!(try_as(&guard, "right:pass", "locked"), Verdict::Locked);
        wait(900);
        fail(&guard, 1, "later");
        assert_eq!(guard.failures().len(), 1);
    }
    #[test]
    fn a_long_source_name_is_cut_short() {
        let (_dir, guard) = guard();
        fail(&guard, 1, &"x".repeat(10_000));
        assert!(guard.failures().keys().all(|from| from.len() == 64));
    }
    #[test]
    fn a_panic_elsewhere_does_not_disable_the_guard() {
        let (_dir, guard) = guard();
        fail(&guard, 5, "a");
        std::thread::scope(|scope| {
            let _ = scope
                .spawn(|| {
                    let _held = guard.failures();
                    panic!("poison the lock");
                })
                .join();
        });
        assert_eq!(try_as(&guard, "right:pass", "a"), Verdict::Locked);
        assert_eq!(try_as(&guard, "right:pass", "b"), Verdict::Ok);
    }
}
