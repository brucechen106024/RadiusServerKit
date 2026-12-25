//! Running commands inside a namespace, and waiting for their effect.
use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

pub(crate) fn ns(net: &str, args: &[&str]) -> Command {
    let mut c = Command::new("ip");
    c.args(["netns", "exec", net]).args(args);
    c
}
pub(crate) fn tool_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|dir| dir.join(name).is_file()))
        .unwrap_or(false)
}
pub(crate) fn wait(test: impl Fn() -> bool, seconds: u64) -> bool {
    let until = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < until {
        if test() {
            return true;
        }
        thread::sleep(Duration::from_millis(400));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_confined_to_the_namespace() {
        let cmd = ns("rsk-a-1", &["ping", "x"]);
        assert_eq!(cmd.get_program(), "ip");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["netns", "exec", "rsk-a-1", "ping", "x"]);
    }
    #[test]
    fn tools_are_looked_up_on_the_path() {
        assert!(tool_exists(if cfg!(windows) { "cmd.exe" } else { "sh" }));
        assert!(!tool_exists("rsk-no-such-tool"));
    }
    #[test]
    fn waiting_stops_at_success_or_at_the_limit() {
        let start = Instant::now();
        assert!(wait(|| true, 30));
        assert!(!wait(|| false, 1));
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
