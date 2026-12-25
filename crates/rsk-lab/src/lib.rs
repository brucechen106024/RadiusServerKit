//! One-client private network namespace runner; no host physical NIC or route modifications.
use anyhow::{bail, Context, Result};
use rsk_core::{aggregate, capture, capture_input, random_hex, Case, Report, Status};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
const DATA: &str = "/var/lib/radiusserverkit";
const TOOLS: &[&str] = &[
    "ip",
    "freeradius",
    "radclient",
    "openssl",
    "nft",
    "hostapd",
    "hostapd_cli",
    "wpa_supplicant",
    "wpa_cli",
    "ping",
    "tcpdump",
    "eapol_test",
    "tshark",
];
/// The supplicant only says that EAP failed; the RADIUS log has to name the certificate.
fn certificate_rejected(supplicant_log: &str, radius_log: &str) -> bool {
    supplicant_log.contains("CTRL-EVENT-EAP-FAILURE")
        && radius_log.contains("Alert write:fatal:unknown CA")
}
/// A crashed authenticator also reports no authorized station, so it must still be answering.
fn stayed_denied(authenticator_alive: bool, authorized: bool) -> bool {
    authenticator_alive && !authorized
}
/// Packets the capture must contain before a wired run counts as evidence.
fn missing_packets(decoded: &str) -> Vec<&'static str> {
    [
        "EAPOL",
        "Access-Accept",
        "Access-Reject",
        "ICMP echo request",
        "ICMP echo reply",
    ]
    .into_iter()
    .filter(|packet| !decoded.contains(packet))
    .collect()
}
fn ns(net: &str, args: &[&str]) -> Command {
    let mut c = Command::new("ip");
    c.args(["netns", "exec", net]).args(args);
    c
}
fn tool_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|dir| dir.join(name).is_file()))
        .unwrap_or(false)
}
pub fn capabilities() -> serde_json::Value {
    let tools: serde_json::Map<String, serde_json::Value> = TOOLS
        .iter()
        .map(|n| (n.to_string(), json!(tool_exists(n))))
        .collect();
    json!({"tools":tools,"wireless_module":Path::new("/sys/module/mac80211_hwsim").exists(),"note":"Runtime requires actual Linux namespace capabilities; wireless runner is not implemented."})
}
fn strp(p: &Path) -> Result<&str> {
    p.to_str().context("Non UTF8 path")
}
fn wait(test: impl Fn() -> bool, seconds: u64) -> bool {
    let until = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < until {
        if test() {
            return true;
        }
        thread::sleep(Duration::from_millis(400));
    }
    false
}
struct Lab {
    id: String,
    dir: PathBuf,
    auth: String,
    client: String,
    created: Vec<String>,
    children: Vec<Child>,
    cases: Vec<Case>,
    secret: String,
    password: String,
}
impl Lab {
    fn new() -> Result<Self> {
        let id = random_hex(6);
        let dir = Path::new(DATA).join("labs").join(&id);
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o750))?;
        }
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
    fn case(&mut self, name: &str, ok: bool, detail: &str) {
        self.cases.push(Case {
            name: name.into(),
            status: if ok { Status::Pass } else { Status::Fail },
            detail: detail.into(),
        });
    }
    fn spawn(&mut self, net: &str, name: &str, args: &[&str]) -> Result<()> {
        let log = fs::File::create(self.dir.join(format!("{name}.log")))?;
        let child = ns(net, args)
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()?;
        self.children.push(child);
        Ok(())
    }
    fn start(&mut self, wired: bool) -> Result<()> {
        // manage.sh runs with umask 077, so the shared parent would block the freerad user.
        let labs = Path::new(DATA).join("labs");
        capture(Command::new("chown").args(["root:freerad", strp(&labs)?]))?
            .ensure("lab parent ownership")?;
        capture(Command::new("chmod").args(["750", strp(&labs)?]))?
            .ensure("lab parent permissions")?;
        capture(Command::new("chown").args(["root:freerad", strp(&self.dir)?]))?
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
        capture(Command::new("chmod").args(["600", strp(&secret)?]))?
            .ensure("secret permissions")?;
        let auth = self.auth.clone();
        let res = capture(&mut ns(&auth, &["freeradius", "-XC", "-d", strp(&raddb)?]))?;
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
            &["freeradius", "-f", "-l", "stdout", "-d", strp(&raddb)?],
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
    fn supplicant_config(&self) -> String {
        format!("ap_scan=0\nnetwork={{\n key_mgmt=IEEE8021X\n eap=TLS\n identity=\"lab-client\"\n ca_cert=\"{0}/pki/ca.pem\"\n domain_suffix_match=\"radiusserverkit\"\n client_cert=\"{0}/pki/client.pem\"\n private_key=\"{0}/pki/client.key\"\n eapol_flags=0\n}}\n",self.dir.display())
    }
    fn direct(&mut self) -> Result<()> {
        for (name, pw, expect) in [
            ("valid_password", self.password.clone(), "Access-Accept"),
            ("invalid_password", random_hex(16), "Access-Reject"),
        ] {
            let payload=format!("User-Name = \"lab-user\"\nUser-Password = \"{pw}\"\nMessage-Authenticator = 0x00\n");
            let secret = self.dir.join("secret");
            let out = capture_input(
                &mut ns(
                    &self.auth,
                    &[
                        "radclient",
                        "-r",
                        "1",
                        "-t",
                        "4",
                        "-S",
                        strp(&secret)?,
                        "127.0.0.1:1812",
                        "auth",
                    ],
                ),
                payload.as_bytes(),
            )?;
            self.case(name, (out.stdout + &out.stderr).contains(expect), expect);
        }
        if tool_exists("eapol_test") {
            let cfg = self.dir.join("eapol.conf");
            fs::write(&cfg, self.supplicant_config())?;
            let out = capture(&mut ns(
                &self.auth,
                &[
                    "eapol_test",
                    "-c",
                    strp(&cfg)?,
                    "-a",
                    "127.0.0.1",
                    "-s",
                    &self.secret,
                    "-t",
                    "20",
                ],
            ))?;
            self.case(
                "direct_eap_tls",
                out.exit_code == 0 && out.stdout.contains("SUCCESS"),
                "Expected EAP success",
            );
        } else {
            self.cases.push(Case {
                name: "direct_eap_tls".into(),
                status: Status::Blocked,
                detail: "eapol_test unavailable".into(),
            });
        }
        Ok(())
    }
    fn wired(&mut self) -> Result<()> {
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
            let rule = if allow {
                "flush chain inet rsk gate\n"
            } else {
                "flush chain inet rsk gate\nadd rule inet rsk gate iifname \"rska0\" drop\n"
            };
            capture_input(&mut ns(&a, &["nft", "-f", "-"]), rule.as_bytes())?.ensure("gate")?;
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
                strp(&pcap)?,
            ],
        )?;
        let hdir = self.dir.join("hostap");
        let wdir = self.dir.join("wpa");
        fs::create_dir(&hdir)?;
        fs::create_dir(&wdir)?;
        let h = self.dir.join("hostapd.conf");
        fs::write(&h,format!("interface=rska0\ndriver=wired\nieee8021x=1\neap_server=0\nauth_server_addr=127.0.0.1\nauth_server_port=1812\nauth_server_shared_secret={}\nctrl_interface={}\n",self.secret,hdir.display()))?;
        let w = self.dir.join("wpa.conf");
        fs::write(
            &w,
            format!(
                "ctrl_interface={}\n{}",
                wdir.display(),
                self.supplicant_config()
            ),
        )?;
        self.spawn(&a, "hostapd", &["hostapd", strp(&h)?])?;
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
                strp(&w)?,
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
            .map(|x| x.exit_code == 0 && x.stdout.contains("[AUTHORIZED]"))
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
                &["wpa_cli", "-p", strp(&wdir)?, "-i", "rskc0", "logoff"],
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
            strp(&rogue_key)?,
            "-out",
            strp(&rogue_pem)?,
        ]))?
        .ensure("untrusted client certificate")?;
        let rogue = self.dir.join("rogue.conf");
        let text = format!(
            "ctrl_interface={}\n{}",
            wdir.display(),
            self.supplicant_config()
        )
        .replace("/pki/client.pem", "/rogue.pem")
        .replace("/pki/client.key", "/rogue.key");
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
        let decoded = capture(Command::new("tcpdump").args(["-nr", strp(&pcap)?]))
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
        self.spawn(net, name, &["hostapd", strp(config)?])?;
        if !wait(|| control.join("rska0").exists(), 10) {
            bail!("hostapd control socket unavailable");
        }
        Ok(())
    }
    fn stop_last_child(&mut self) {
        if let Some(mut child) = self.children.pop() {
            let _ = child.kill();
            let _ = child.wait();
        }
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
                strp(config)?,
            ],
        )?;
        let log = self.dir.join(format!("{name}.log"));
        Ok(wait(
            || fs::read_to_string(&log).is_ok_and(|t| t.contains(event)),
            30,
        ))
    }
    fn cleanup(&mut self) {
        for child in self.children.iter_mut().rev() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.children.clear();
        for n in self.created.iter().rev() {
            let _ = capture(Command::new("ip").args(["netns", "del", n]));
        }
        self.created.clear();
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.cleanup();
    }
}
pub fn run(mode: &str, keep: bool) -> Result<Report> {
    if !["direct", "wired", "wireless"].contains(&mode) {
        bail!("Invalid lab mode")
    }
    let required = if mode == "wired" {
        &TOOLS[..11]
    } else {
        &TOOLS[..4]
    };
    if mode == "wireless" || required.iter().any(|x| !tool_exists(x)) {
        let report = Report {
            run_id: random_hex(6),
            mode: mode.into(),
            status: Status::Blocked,
            cases: vec![Case {
                name: "capability".into(),
                status: Status::Blocked,
                detail: "Missing required tools or wireless runner not implemented".into(),
            }],
        };
        save_report(&report)?;
        return Ok(report);
    }
    let mut lab = Lab::new()?;
    let result = lab.start(mode == "wired").and_then(|_| {
        if mode == "wired" {
            lab.wired()
        } else {
            lab.direct()
        }
    });
    if let Err(e) = result {
        lab.cases.push(Case {
            name: "runner".into(),
            status: Status::Fail,
            detail: format!(
                "{}; inspect retained root-only evidence",
                e.to_string().chars().take(300).collect::<String>()
            ),
        });
    }
    lab.cleanup();
    let report = Report {
        run_id: lab.id.clone(),
        mode: mode.into(),
        status: aggregate(&lab.cases),
        cases: lab.cases.clone(),
    };
    save_report(&report)?;
    if !keep {
        fs::remove_dir_all(&lab.dir)?;
    }
    Ok(report)
}
fn save_report(report: &Report) -> Result<()> {
    let dir = Path::new(DATA).join("reports");
    fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{}.json", report.run_id));
    fs::write(&file, serde_json::to_vec_pretty(report)?)?;
    capture(Command::new("chown").args(["root:rskweb", strp(&file)?]))?.ensure("report owner")?;
    capture(Command::new("chmod").args(["640", strp(&file)?]))?.ensure("report mode")?;
    Ok(())
}

#[cfg(test)]
mod verdict_tests {
    use super::*;

    const FAILURE: &str = "rskc0: CTRL-EVENT-EAP-FAILURE EAP authentication failed";
    const UNKNOWN_CA: &str = "(11) eap_tls: ERROR: (TLS) TLS - Alert write:fatal:unknown CA";

    #[test]
    fn certificate_rejection_needs_the_server_to_say_so() {
        assert!(certificate_rejected(FAILURE, UNKNOWN_CA));
        assert!(!certificate_rejected(
            FAILURE,
            "Info: Ready to process requests"
        ));
        assert!(!certificate_rejected("", UNKNOWN_CA));
    }

    #[test]
    fn an_incomplete_capture_is_not_evidence() {
        let full = "EAPOL start\nRADIUS, Access-Accept (2)\nRADIUS, Access-Reject (3)\nICMP echo request\nICMP echo reply";
        assert!(missing_packets(full).is_empty());
        assert_eq!(missing_packets("").len(), 5);
        assert_eq!(
            missing_packets(&full.replace("Access-Reject", "")),
            ["Access-Reject"]
        );
    }
    #[test]
    fn a_dead_authenticator_proves_nothing() {
        assert!(stayed_denied(true, false));
        assert!(!stayed_denied(false, false));
        assert!(!stayed_denied(true, true));
    }
}
