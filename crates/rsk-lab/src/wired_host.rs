//! The wired run on a real network: a veth pair between two namespaces, hostapd,
//! wpa_supplicant, an nftables gate and a packet capture.
use crate::{
    lab::Lab,
    system::{ns, wait},
    verdict::certificate_rejected,
    wired::{scenario, Client, Wire},
};
use anyhow::{bail, Context, Result};
use rsk_core::{capture, capture_input, path_str};
use std::{fs, path::Path, path::PathBuf, process::Command, thread, time::Duration};

/// Rules of the private data-plane gate: closed drops everything from the supplicant side.
fn gate_rules(allow: bool) -> &'static str {
    if allow {
        "flush chain inet rsk gate\n"
    } else {
        "flush chain inet rsk gate\nadd rule inet rsk gate iifname \"rska0\" drop\n"
    }
}
fn authenticator_config(secret: &str, control: &Path) -> String {
    format!("interface=rska0\ndriver=wired\nieee8021x=1\neap_server=0\nauth_server_addr=127.0.0.1\nauth_server_port=1812\nauth_server_shared_secret={secret}\nctrl_interface={}\n", control.display())
}
fn rogue_config(supplicant: &str) -> String {
    supplicant
        .replace("/pki/client.pem", "/rogue.pem")
        .replace("/pki/client.key", "/rogue.key")
}
fn is_authorized(exit_code: i32, station: &str) -> bool {
    exit_code == 0 && station.contains("[AUTHORIZED]")
}

struct Host<'a> {
    lab: &'a mut Lab,
    /// Namespace of the authenticator and RADIUS server, and of the supplicant.
    auth: String,
    client: String,
    mac: String,
    /// Control socket directories and configurations of hostapd and wpa_supplicant.
    hdir: PathBuf,
    wdir: PathBuf,
    hconf: PathBuf,
    wconf: PathBuf,
    pcap: PathBuf,
}

impl Lab {
    pub(crate) fn wired(&mut self) -> Result<()> {
        let dir = self.dir.clone();
        scenario(&mut Host {
            auth: self.auth.clone(),
            client: self.client.clone(),
            mac: String::new(),
            hdir: dir.join("hostap"),
            wdir: dir.join("wpa"),
            hconf: dir.join("hostapd.conf"),
            wconf: dir.join("wpa.conf"),
            pcap: dir.join("wired.pcap"),
            lab: self,
        })
    }
}

impl Host<'_> {
    fn hostapd_cli(&self, args: &[&str]) -> Command {
        let mut all = vec![
            "hostapd_cli",
            "-p",
            self.hdir.to_str().unwrap_or(""),
            "-i",
            "rska0",
        ];
        all.extend_from_slice(args);
        ns(&self.auth, &all)
    }
    fn supplicant(&mut self, name: &str, config: &Path) -> Result<()> {
        self.lab.spawn(
            &self.client,
            name,
            &[
                "wpa_supplicant",
                "-D",
                "wired",
                "-i",
                "rskc0",
                "-c",
                path_str(config)?,
            ],
        )
    }
    fn authenticator(&mut self, name: &str) -> Result<()> {
        self.lab
            .spawn(&self.auth, name, &["hostapd", path_str(&self.hconf)?])?;
        if !wait(|| self.hdir.join("rska0").exists(), 10) {
            bail!("hostapd control socket unavailable");
        }
        Ok(())
    }
    /// Replace hostapd (the newest child) so that no earlier session state is reused.
    fn restart_authenticator(&mut self, name: &str) -> Result<()> {
        self.lab.stop_last_child();
        fs::remove_dir_all(&self.hdir)?;
        fs::create_dir(&self.hdir)?;
        self.authenticator(name)
    }
    fn with_control(&self, supplicant: String) -> String {
        format!("ctrl_interface={}\n{supplicant}", self.wdir.display())
    }
    /// A supplicant configuration with a certificate from an untrusted issuer.
    fn rogue(&self) -> Result<PathBuf> {
        let key = self.lab.dir.join("rogue.key");
        let pem = self.lab.dir.join("rogue.pem");
        capture(Command::new("openssl").args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=lab-client",
            "-addext",
            "extendedKeyUsage=clientAuth",
            "-keyout",
            path_str(&key)?,
            "-out",
            path_str(&pem)?,
        ]))?
        .ensure("untrusted client certificate")?;
        let config = self.lab.dir.join("rogue.conf");
        let text = rogue_config(&self.with_control(self.lab.supplicant_config()));
        fs::write(&config, text)?;
        Ok(config)
    }
}

impl Wire for Host<'_> {
    fn connect(&mut self) -> Result<()> {
        let (a, c) = (&self.auth, &self.client);
        capture(Command::new("ip").args([
            "link", "add", "rska0", "netns", a, "type", "veth", "peer", "name", "rskc0", "netns", c,
        ]))?
        .ensure("isolated veth pair")?;
        for (n, dev, addr) in [(a, "rska0", "198.18.0.1/30"), (c, "rskc0", "198.18.0.2/30")] {
            capture(Command::new("ip").args(["-n", n, "addr", "add", addr, "dev", dev]))?
                .ensure("lab address")?;
            capture(Command::new("ip").args(["-n", n, "link", "set", dev, "up"]))?
                .ensure("lab interface")?;
        }
        let info = capture(Command::new("ip").args(["-n", c, "-j", "link", "show", "rskc0"]))?
            .ensure("client MAC")?;
        let value: serde_json::Value = serde_json::from_str(&info.stdout)?;
        self.mac = value[0]["address"]
            .as_str()
            .context("MAC unavailable")?
            .to_string();
        capture(&mut ns(a, &["nft", "add", "table", "inet", "rsk"]))?
            .ensure("private nft table")?;
        capture(&mut ns(
            a,
            &[
                "nft",
                "add",
                "chain",
                "inet",
                "rsk",
                "gate",
                "{ type filter hook input priority 0; policy accept; }",
            ],
        ))?
        .ensure("private nft chain")?;
        Ok(())
    }
    fn gate(&mut self, allow: bool) -> Result<()> {
        capture_input(
            &mut ns(&self.auth, &["nft", "-f", "-"]),
            gate_rules(allow).as_bytes(),
        )?
        .ensure("gate")?;
        Ok(())
    }
    fn ping(&self) -> bool {
        let args = ["ping", "-c", "1", "-W", "1", "198.18.0.1"];
        capture(&mut ns(&self.client, &args))
            .map(|x| x.exit_code == 0)
            .unwrap_or(false)
    }
    fn start_capture(&mut self) -> Result<()> {
        self.lab.spawn(
            &self.auth,
            "capture",
            &[
                "tcpdump",
                "-U",
                "--immediate-mode",
                "-i",
                "any",
                "-Z",
                "root",
                "-w",
                path_str(&self.pcap)?,
            ],
        )
    }
    fn start_peers(&mut self) -> Result<()> {
        fs::create_dir(&self.hdir)?;
        fs::create_dir(&self.wdir)?;
        fs::write(
            &self.hconf,
            authenticator_config(&self.lab.secret, &self.hdir),
        )?;
        fs::write(&self.wconf, self.with_control(self.lab.supplicant_config()))?;
        self.authenticator("hostapd")?;
        self.supplicant("supplicant", &self.wconf.clone())
    }
    fn authorized(&self) -> bool {
        capture(&mut self.hostapd_cli(&["sta", &self.mac]))
            .map(|x| is_authorized(x.exit_code, &x.stdout))
            .unwrap_or(false)
    }
    fn alive(&self) -> bool {
        capture(&mut self.hostapd_cli(&["ping"])).is_ok_and(|x| x.stdout.contains("PONG"))
    }
    fn logoff(&mut self) -> Result<()> {
        let wdir = path_str(&self.wdir)?;
        // The judgement is on the authenticator afterwards, not on this command.
        let _ = capture(&mut ns(
            &self.client,
            &["wpa_cli", "-p", wdir, "-i", "rskc0", "logoff"],
        ));
        Ok(())
    }
    fn stop_client(&mut self) {
        // The supplicant is the newest child.
        self.lab.stop_last_child();
    }
    fn attempt(&mut self, client: Client) -> Result<bool> {
        let (authenticator, name, config, event) = match client {
            Client::Rogue => (
                "hostapd-rogue",
                "rogue",
                self.rogue()?,
                "CTRL-EVENT-EAP-FAILURE",
            ),
            Client::RadiusDown => (
                "hostapd-down",
                "radius-down",
                self.wconf.clone(),
                "CTRL-EVENT-EAP-STARTED",
            ),
        };
        self.restart_authenticator(authenticator)?;
        self.supplicant(name, &config)?;
        let log = self.lab.dir.join(format!("{name}.log"));
        Ok(wait(
            || fs::read_to_string(&log).is_ok_and(|t| t.contains(event)),
            30,
        ))
    }
    fn certificate_rejected(&self) -> bool {
        let read = |name: &str| fs::read_to_string(self.lab.dir.join(name)).unwrap_or_default();
        certificate_rejected(&read("rogue.log"), &read("radius.log"))
    }
    fn stop_radius(&mut self) -> Result<()> {
        // The RADIUS server is the first child.
        if let Some(radius) = self.lab.children.first_mut() {
            radius.kill()?;
            radius.wait()?;
        }
        Ok(())
    }
    fn captured(&mut self) -> Result<String> {
        // Stop tcpdump (the second child) with SIGINT so that it flushes, then read what it saw.
        if let Some(tcpdump) = self.lab.children.get_mut(1) {
            capture(Command::new("kill").args(["-INT", &tcpdump.id().to_string()]))?
                .ensure("stop capture")?;
            tcpdump.wait()?;
        }
        Ok(
            capture(Command::new("tcpdump").args(["-nr", path_str(&self.pcap)?]))
                .map(|x| x.stdout)
                .unwrap_or_default(),
        )
    }
    fn wait(&self, test: &dyn Fn(&Self) -> bool, seconds: u64) -> bool {
        wait(|| test(self), seconds)
    }
    fn pause(&mut self, seconds: u64) {
        thread::sleep(Duration::from_secs(seconds));
    }
    fn record(&mut self, name: &str, ok: bool, detail: &str) {
        self.lab.case(name, ok, detail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closed_gate_drops_the_supplicant_side() {
        assert!(gate_rules(false).contains("iifname \"rska0\" drop"));
        assert!(!gate_rules(true).contains("drop"));
        assert!(gate_rules(true).starts_with("flush chain"));
    }
    #[test]
    fn only_the_authorized_flag_authorizes() {
        assert!(is_authorized(0, "flags=[AUTH][AUTHORIZED]"));
        assert!(!is_authorized(1, "[AUTHORIZED]"));
        assert!(!is_authorized(0, "flags=[AUTH]"));
    }
    #[test]
    fn the_authenticator_uses_the_lab_radius_secret() {
        let text = authenticator_config("s3cret", Path::new("/run/h"));
        assert!(text.contains("auth_server_shared_secret=s3cret\n"));
        assert!(text.contains("ctrl_interface=/run/h\n") && text.contains("ieee8021x=1\n"));
    }
    #[test]
    fn the_rogue_client_presents_the_untrusted_certificate() {
        let text = rogue_config(
            "ca=\"/d/pki/ca.pem\" cert=\"/d/pki/client.pem\" key=\"/d/pki/client.key\"",
        );
        assert_eq!(
            text,
            "ca=\"/d/pki/ca.pem\" cert=\"/d/rogue.pem\" key=\"/d/rogue.key\""
        );
    }
}
