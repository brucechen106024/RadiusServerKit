//! One lab run: its namespaces, child processes, RADIUS server and recorded cases.
use crate::{
    system::{ns, wait},
    DATA,
};
use anyhow::{bail, Result};
use rsk_core::{capture, path_str, random_hex, set_mode, Case, Status};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub(crate) struct Lab {
    pub(crate) id: String,
    pub(crate) dir: PathBuf,
    pub(crate) auth: String,
    pub(crate) client: String,
    pub(crate) created: Vec<String>,
    pub(crate) children: Vec<Child>,
    pub(crate) cases: Vec<Case>,
    pub(crate) secret: String,
    pub(crate) password: String,
}
impl Lab {
    pub(crate) fn new() -> Result<Self> {
        let id = random_hex(6);
        let dir = Path::new(DATA).join("labs").join(&id);
        fs::create_dir_all(&dir)?;
        set_mode(&dir, 0o750)?;
        let auth = format!("rsk-a-{id}");
        let client = format!("rsk-c-{id}");
        fs::write(
            dir.join("owner.json"),
            serde_json::to_vec(&json!({"id":id,"namespaces":[auth,client]}))?,
        )?;
        Ok(Self {
            id,
            dir,
            auth,
            client,
            created: vec![],
            children: vec![],
            cases: vec![],
            secret: String::new(),
            password: random_hex(16),
        })
    }
    pub(crate) fn case(&mut self, name: &str, ok: bool, detail: &str) {
        self.cases.push(Case {
            name: name.into(),
            status: if ok { Status::Pass } else { Status::Fail },
            detail: detail.into(),
        });
    }
    pub(crate) fn spawn(&mut self, net: &str, name: &str, args: &[&str]) -> Result<()> {
        let log = fs::File::create(self.dir.join(format!("{name}.log")))?;
        let child = ns(net, args)
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()?;
        self.children.push(child);
        Ok(())
    }
    pub(crate) fn start(&mut self, wired: bool) -> Result<()> {
        // manage.sh runs with umask 077, so the shared parent would block the freerad user.
        let labs = Path::new(DATA).join("labs");
        capture(Command::new("chown").args(["root:freerad", path_str(&labs)?]))?
            .ensure("lab parent ownership")?;
        capture(Command::new("chmod").args(["750", path_str(&labs)?]))?
            .ensure("lab parent permissions")?;
        capture(Command::new("chown").args(["root:freerad", path_str(&self.dir)?]))?
            .ensure("lab directory ownership")?;
        for n in [self.auth.clone(), self.client.clone()]
            .into_iter()
            .take(if wired { 2 } else { 1 })
        {
            capture(Command::new("ip").args(["netns", "add", &n]))?.ensure("create namespace")?;
            self.created.push(n.clone());
            capture(Command::new("ip").args(["-n", &n, "link", "set", "lo", "up"]))?
                .ensure("loopback")?;
        }
        let pki = self.dir.join("pki");
        let raddb = self.dir.join("raddb");
        rsk_pki::generate(&pki, true)?;
        self.secret = rsk_pki::make_radius_config(&raddb, &pki, Some(&self.password))?;
        let secret = self.dir.join("secret");
        fs::write(&secret, format!("{}\n", self.secret))?;
        capture(Command::new("chmod").args(["600", path_str(&secret)?]))?
            .ensure("secret permissions")?;
        let auth = self.auth.clone();
        let res = capture(&mut ns(
            &auth,
            &["freeradius", "-XC", "-d", path_str(&raddb)?],
        ))?;
        self.case(
            "radius_config",
            res.exit_code == 0,
            "FreeRADIUS configuration check",
        );
        if res.exit_code != 0 {
            fs::write(self.dir.join("config.log"), res.stderr + &res.stdout)?;
            bail!("RADIUS config failed");
        }
        self.spawn(
            &auth,
            "radius",
            &["freeradius", "-f", "-l", "stdout", "-d", path_str(&raddb)?],
        )?;
        let ready = wait(
            || {
                capture(&mut ns(&auth, &["ss", "-H", "-lun"]))
                    .map(|o| o.stdout.contains(":1812"))
                    .unwrap_or(false)
            },
            20,
        );
        self.case("radius_listener", ready, "UDP 1812 in isolated namespace");
        if !ready {
            bail!("No RADIUS listener");
        }
        Ok(())
    }
    pub(crate) fn supplicant_config(&self) -> String {
        format!("ap_scan=0\nnetwork={{\n key_mgmt=IEEE8021X\n eap=TLS\n identity=\"lab-client\"\n ca_cert=\"{0}/pki/ca.pem\"\n domain_suffix_match=\"radiusserverkit\"\n client_cert=\"{0}/pki/client.pem\"\n private_key=\"{0}/pki/client.key\"\n eapol_flags=0\n}}\n",self.dir.display())
    }
    pub(crate) fn stop_last_child(&mut self) {
        if let Some(mut child) = self.children.pop() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    /// Stops the children and removes the namespaces. Returns what is still left; those stay
    /// owned, so that dropping the lab tries them again.
    pub(crate) fn cleanup(&mut self) -> Vec<String> {
        release(&mut self.children, |child| {
            // kill() fails on a child that already exited; wait() is what proves it is gone.
            let _ = child.kill();
            child.wait().is_ok()
        });
        release(&mut self.created, |n| {
            capture(Command::new("ip").args(["netns", "del", n])).is_ok_and(|o| o.exit_code == 0)
        });
        let processes = self.children.iter().map(|c| format!("process {}", c.id()));
        let namespaces = self.created.iter().map(|n| format!("namespace {n}"));
        processes.chain(namespaces).collect()
    }
}
/// Frees the newest first and keeps what could not be freed.
fn release<T>(owned: &mut Vec<T>, mut free: impl FnMut(&mut T) -> bool) {
    for index in (0..owned.len()).rev() {
        if free(&mut owned[index]) {
            owned.remove(index);
        }
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_could_not_be_released_stays_owned() {
        let mut owned = vec!["a", "stuck", "c"];
        let mut tried = Vec::new();
        release(&mut owned, |item| {
            tried.push(*item);
            *item != "stuck"
        });
        assert_eq!(tried, ["c", "stuck", "a"], "newest first, all attempted");
        assert_eq!(owned, ["stuck"]);
    }
}
