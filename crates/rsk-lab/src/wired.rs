//! The wired 802.1X run: authenticator, supplicant, data-plane gate and negative cases.
use crate::{
    lab::Lab,
    system::{ns, wait},
    verdict::{certificate_rejected, missing_packets, stayed_denied},
};
use anyhow::{bail, Context, Result};
use rsk_core::{capture, capture_input, path_str};
use std::{fs, path::Path, process::Command, thread, time::Duration};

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

impl Lab {
    pub(crate) fn wired(&mut self) -> Result<()> {
        let a = self.auth.clone();
        let c = self.client.clone();
        capture(Command::new("ip").args([
            "link", "add", "rska0", "netns", &a, "type", "veth", "peer", "name", "rskc0", "netns",
            &c,
        ]))?
        .ensure("isolated veth pair")?;
        for (n, dev, addr) in [
            (&a, "rska0", "198.18.0.1/30"),
            (&c, "rskc0", "198.18.0.2/30"),
        ] {
            capture(Command::new("ip").args(["-n", n, "addr", "add", addr, "dev", dev]))?
                .ensure("lab address")?;
            capture(Command::new("ip").args(["-n", n, "link", "set", dev, "up"]))?
                .ensure("lab interface")?;
        }
        let info = capture(Command::new("ip").args(["-n", &c, "-j", "link", "show", "rskc0"]))?
            .ensure("client MAC")?;
        let value: serde_json::Value = serde_json::from_str(&info.stdout)?;
        let mac = value[0]["address"]
            .as_str()
            .context("MAC unavailable")?
            .to_string();
        capture(&mut ns(&a, &["nft", "add", "table", "inet", "rsk"]))?
            .ensure("private nft table")?;
        capture(&mut ns(
            &a,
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
        let gate = |allow: bool| -> Result<()> {
            capture_input(
                &mut ns(&a, &["nft", "-f", "-"]),
                gate_rules(allow).as_bytes(),
            )?
            .ensure("gate")?;
            Ok(())
        };
        let ping = || {
            capture(&mut ns(&c, &["ping", "-c", "1", "-W", "1", "198.18.0.1"]))
                .map(|x| x.exit_code == 0)
                .unwrap_or(false)
        };
        gate(false)?;
        self.case("preauth_data_plane", !ping(), "Private ICMP blocked");
        let pcap = self.dir.join("wired.pcap");
        self.spawn(
            &a,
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
                path_str(&pcap)?,
            ],
        )?;
        let hdir = self.dir.join("hostap");
        let wdir = self.dir.join("wpa");
        fs::create_dir(&hdir)?;
        fs::create_dir(&wdir)?;
        let h = self.dir.join("hostapd.conf");
        fs::write(&h, authenticator_config(&self.secret, &hdir))?;
        let w = self.dir.join("wpa.conf");
        fs::write(
            &w,
            format!(
                "ctrl_interface={}\n{}",
                wdir.display(),
                self.supplicant_config()
            ),
        )?;
        self.spawn(&a, "hostapd", &["hostapd", path_str(&h)?])?;
        if !wait(|| hdir.join("rska0").exists(), 10) {
            bail!("hostapd control socket unavailable");
        }
        self.spawn(
            &c,
            "supplicant",
            &[
                "wpa_supplicant",
                "-D",
                "wired",
                "-i",
                "rskc0",
                "-c",
                path_str(&w)?,
            ],
        )?;
        let authorized = || {
            capture(&mut ns(
                &a,
                &[
                    "hostapd_cli",
                    "-p",
                    hdir.to_str().unwrap_or(""),
                    "-i",
                    "rska0",
                    "sta",
                    &mac,
                ],
            ))
            .map(|x| is_authorized(x.exit_code, &x.stdout))
            .unwrap_or(false)
        };
        let alive = || {
            capture(&mut ns(
                &a,
                &[
                    "hostapd_cli",
                    "-p",
                    hdir.to_str().unwrap_or(""),
                    "-i",
                    "rska0",
                    "ping",
                ],
            ))
            .is_ok_and(|x| x.stdout.contains("PONG"))
        };
        // In the negative cases the gate follows the authenticator, so that a wrong
        // authorization lets the ping through and fails the data-plane case.
        let follow = || gate(authorized());
        let pass = wait(|| authorized(), 30);
        self.case(
            "wired_eap_tls",
            pass,
            "Actual authenticator AUTHORIZED flag",
        );
        if pass {
            gate(true)?;
            self.case("postauth_data_plane", ping(), "Private ICMP allowed");
            let _ = capture(&mut ns(
                &c,
                &["wpa_cli", "-p", path_str(&wdir)?, "-i", "rskc0", "logoff"],
            ));
            let deauth = wait(|| stayed_denied(alive(), authorized()), 15);
            follow()?;
            self.case("logoff_authenticator", deauth, "Authenticator deauthorized");
            self.case("logoff_data_plane", !ping(), "Private ICMP blocked");
        } else {
            self.case("failed_auth_fail_closed", !ping(), "Private ICMP blocked");
        }
        gate(false)?;
        // Negative cases. Each needs proof that an attempt really happened, so that a supplicant
        // which never started cannot pass.
        self.stop_last_child();
        let rogue_key = self.dir.join("rogue.key");
        let rogue_pem = self.dir.join("rogue.pem");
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
            path_str(&rogue_key)?,
            "-out",
            path_str(&rogue_pem)?,
        ]))?
        .ensure("untrusted client certificate")?;
        let rogue = self.dir.join("rogue.conf");
        let text = rogue_config(&format!(
            "ctrl_interface={}\n{}",
            wdir.display(),
            self.supplicant_config()
        ));
        fs::write(&rogue, text)?;
        self.restart_authenticator(&a, "hostapd-rogue", &h, &hdir)?;
        self.attempt(&c, "rogue", &rogue, "CTRL-EVENT-EAP-FAILURE")?;
        let read = |name: &str| fs::read_to_string(self.dir.join(name)).unwrap_or_default();
        let rejected = certificate_rejected(&read("rogue.log"), &read("radius.log"));
        self.case(
            "untrusted_client_rejected",
            rejected && stayed_denied(alive(), authorized()),
            "Server reported unknown CA and never authorized",
        );
        follow()?;
        self.case(
            "untrusted_client_data_plane",
            !ping(),
            "Private ICMP blocked",
        );
        self.stop_last_child();
        // The RADIUS server is the first child; stop it and retry with the valid identity.
        if let Some(radius) = self.children.first_mut() {
            radius.kill()?;
            radius.wait()?;
        }
        self.restart_authenticator(&a, "hostapd-down", &h, &hdir)?;
        let tried = self.attempt(&c, "radius-down", &w, "CTRL-EVENT-EAP-STARTED")?;
        thread::sleep(Duration::from_secs(15));
        self.case(
            "radius_down_not_authorized",
            tried && stayed_denied(alive(), authorized()),
            "Attempt started but never authorized",
        );
        follow()?;
        self.case("radius_down_data_plane", !ping(), "Private ICMP blocked");
        // Stop tcpdump (the second child) with SIGINT so that it flushes, then read what it saw.
        if let Some(tcpdump) = self.children.get_mut(1) {
            capture(Command::new("kill").args(["-INT", &tcpdump.id().to_string()]))?
                .ensure("stop capture")?;
            tcpdump.wait()?;
        }
        let decoded = capture(Command::new("tcpdump").args(["-nr", path_str(&pcap)?]))
            .map(|x| x.stdout)
            .unwrap_or_default();
        let missing = missing_packets(&decoded);
        self.case(
            "packet_evidence",
            missing.is_empty(),
            &format!("Capture lacks: [{}]", missing.join(", ")),
        );
        Ok(())
    }
    /// Replace hostapd (the newest child) so that no earlier session state is reused.
    fn restart_authenticator(
        &mut self,
        net: &str,
        name: &str,
        config: &Path,
        control: &Path,
    ) -> Result<()> {
        self.stop_last_child();
        fs::remove_dir_all(control)?;
        fs::create_dir(control)?;
        self.spawn(net, name, &["hostapd", path_str(config)?])?;
        if !wait(|| control.join("rska0").exists(), 10) {
            bail!("hostapd control socket unavailable");
        }
        Ok(())
    }
    /// Start a supplicant and report whether its log shows `event`.
    fn attempt(&mut self, net: &str, name: &str, config: &Path, event: &str) -> Result<bool> {
        self.spawn(
            net,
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
        )?;
        let log = self.dir.join(format!("{name}.log"));
        Ok(wait(
            || fs::read_to_string(&log).is_ok_and(|t| t.contains(event)),
            30,
        ))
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
