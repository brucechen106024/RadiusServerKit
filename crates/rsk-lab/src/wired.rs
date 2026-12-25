//! The wired 802.1X run: what happens in which order, and what each case is judged on.
//! `wired_host` carries it out on a real network.
use crate::verdict::{missing_packets, stayed_denied};
use anyhow::Result;

/// The clients that must not get access.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Client {
    /// Presents a certificate from an untrusted issuer.
    Rogue,
    /// The valid identity, while the RADIUS server is stopped.
    RadiusDown,
}

/// The network under test; a simulated one in tests.
pub(crate) trait Wire {
    /// Creates the link and the data-plane gate, initially open.
    fn connect(&mut self) -> Result<()>;
    fn gate(&mut self, allow: bool) -> Result<()>;
    /// Whether traffic from the client side gets through.
    fn ping(&self) -> bool;
    fn start_capture(&mut self) -> Result<()>;
    /// Starts the authenticator and a supplicant with the valid identity.
    fn start_peers(&mut self) -> Result<()>;
    fn authorized(&self) -> bool;
    /// Whether the authenticator still answers.
    fn alive(&self) -> bool;
    fn logoff(&mut self) -> Result<()>;
    /// Stops the supplicant that is running.
    fn stop_client(&mut self);
    /// Restarts the authenticator, then lets `client` try. Returns whether an attempt showed.
    fn attempt(&mut self, client: Client) -> Result<bool>;
    /// Whether the logs name the certificate as the reason for the rejection.
    fn certificate_rejected(&self) -> bool;
    fn stop_radius(&mut self) -> Result<()>;
    /// Stops the capture and returns it decoded.
    fn captured(&mut self) -> Result<String>;
    fn wait(&self, test: &dyn Fn(&Self) -> bool, seconds: u64) -> bool
    where
        Self: Sized;
    fn pause(&mut self, seconds: u64);
    fn record(&mut self, name: &str, ok: bool, detail: &str);
}

pub(crate) fn scenario<W: Wire>(net: &mut W) -> Result<()> {
    net.connect()?;
    net.gate(false)?;
    let blocked = !net.ping();
    net.record("preauth_data_plane", blocked, "Private ICMP blocked");
    net.start_capture()?;
    net.start_peers()?;
    let pass = net.wait(&|n| n.authorized(), 30);
    net.record(
        "wired_eap_tls",
        pass,
        "Actual authenticator AUTHORIZED flag",
    );
    if pass {
        net.gate(true)?;
        let open = net.ping();
        net.record("postauth_data_plane", open, "Private ICMP allowed");
        net.logoff()?;
        let deauth = net.wait(&|n| stayed_denied(n.alive(), n.authorized()), 15);
        follow(net)?;
        net.record("logoff_authenticator", deauth, "Authenticator deauthorized");
        blocked_case(net, "logoff_data_plane");
    } else {
        blocked_case(net, "failed_auth_fail_closed");
    }
    net.gate(false)?;
    // Negative cases. Each needs proof that an attempt really happened, so that a supplicant
    // which never started cannot pass.
    net.stop_client();
    net.attempt(Client::Rogue)?;
    let rejected = net.certificate_rejected() && stayed_denied(net.alive(), net.authorized());
    net.record(
        "untrusted_client_rejected",
        rejected,
        "Server reported unknown CA and never authorized",
    );
    follow(net)?;
    blocked_case(net, "untrusted_client_data_plane");
    net.stop_client();
    net.stop_radius()?;
    let tried = net.attempt(Client::RadiusDown)?;
    net.pause(15);
    let denied = tried && stayed_denied(net.alive(), net.authorized());
    net.record(
        "radius_down_not_authorized",
        denied,
        "Attempt started but never authorized",
    );
    follow(net)?;
    blocked_case(net, "radius_down_data_plane");
    let decoded = net.captured()?;
    let missing = missing_packets(&decoded);
    net.record(
        "packet_evidence",
        missing.is_empty(),
        &format!("Capture lacks: [{}]", missing.join(", ")),
    );
    Ok(())
}
/// In the negative cases the gate follows the authenticator, so that a wrong authorization lets
/// the ping through and fails the data-plane case.
fn follow(net: &mut impl Wire) -> Result<()> {
    let allow = net.authorized();
    net.gate(allow)
}
fn blocked_case(net: &mut impl Wire, name: &str) {
    let blocked = !net.ping();
    net.record(name, blocked, "Private ICMP blocked");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A network whose data plane obeys the gate. The flags say how it misbehaves.
    #[derive(Default)]
    struct Fake {
        events: Vec<String>,
        cases: Vec<(String, bool)>,
        open: bool,
        client: &'static str,
        radius_down: bool,
        refuses_valid_client: bool,
        ignores_logoff: bool,
        accepts_rogue: bool,
        accepts_without_radius: bool,
        no_certificate_evidence: bool,
        authenticator_dies: bool,
        never_attempts: bool,
        empty_capture: bool,
    }
    impl Wire for Fake {
        fn connect(&mut self) -> Result<()> {
            self.events.push("connect".into());
            self.open = true;
            Ok(())
        }
        fn gate(&mut self, allow: bool) -> Result<()> {
            self.events.push(format!("gate {allow}"));
            self.open = allow;
            Ok(())
        }
        fn ping(&self) -> bool {
            self.open
        }
        fn start_capture(&mut self) -> Result<()> {
            self.events.push("capture".into());
            Ok(())
        }
        fn start_peers(&mut self) -> Result<()> {
            self.events.push("peers".into());
            self.client = "valid";
            Ok(())
        }
        fn authorized(&self) -> bool {
            match self.client {
                "valid" => !self.refuses_valid_client,
                "logged off" => self.ignores_logoff,
                "rogue" => self.accepts_rogue,
                "radius-down" => self.accepts_without_radius,
                _ => false,
            }
        }
        fn alive(&self) -> bool {
            !self.authenticator_dies
        }
        fn logoff(&mut self) -> Result<()> {
            self.events.push("logoff".into());
            self.client = "logged off";
            Ok(())
        }
        fn stop_client(&mut self) {
            self.events.push("stop client".into());
            self.client = "";
        }
        fn attempt(&mut self, client: Client) -> Result<bool> {
            // Negative cases start closed, even after a logoff that was ignored.
            assert!(client != Client::Rogue || !self.open, "gate left open");
            self.client = match client {
                Client::Rogue => "rogue",
                Client::RadiusDown => "radius-down",
            };
            assert!(
                client != Client::RadiusDown || self.radius_down,
                "RADIUS must be stopped first"
            );
            self.events.push(format!("attempt {}", self.client));
            Ok(!self.never_attempts)
        }
        fn certificate_rejected(&self) -> bool {
            !self.no_certificate_evidence
        }
        fn stop_radius(&mut self) -> Result<()> {
            self.events.push("stop radius".into());
            self.radius_down = true;
            Ok(())
        }
        fn captured(&mut self) -> Result<String> {
            Ok(if self.empty_capture {
                String::new()
            } else {
                "EAPOL Access-Accept Access-Reject ICMP echo request ICMP echo reply".into()
            })
        }
        fn wait(&self, test: &dyn Fn(&Self) -> bool, _: u64) -> bool {
            test(self)
        }
        fn pause(&mut self, seconds: u64) {
            self.events.push(format!("pause {seconds}"));
        }
        fn record(&mut self, name: &str, ok: bool, _: &str) {
            self.cases.push((name.into(), ok));
        }
    }
    fn run(mut fake: Fake) -> Fake {
        scenario(&mut fake).unwrap();
        fake
    }
    fn failed(fake: &Fake) -> Vec<&str> {
        let failed = fake.cases.iter().filter(|case| !case.1);
        failed.map(|case| case.0.as_str()).collect()
    }

    #[test]
    fn a_healthy_run_passes_every_case_and_ends_closed() {
        let fake = run(Fake::default());
        let names: Vec<_> = fake.cases.iter().map(|case| case.0.as_str()).collect();
        assert_eq!(
            names,
            [
                "preauth_data_plane",
                "wired_eap_tls",
                "postauth_data_plane",
                "logoff_authenticator",
                "logoff_data_plane",
                "untrusted_client_rejected",
                "untrusted_client_data_plane",
                "radius_down_not_authorized",
                "radius_down_data_plane",
                "packet_evidence",
            ]
        );
        assert!(failed(&fake).is_empty(), "{:?}", failed(&fake));
        assert!(!fake.open);
    }
    #[test]
    fn the_gate_is_closed_before_any_client_can_authenticate() {
        let fake = run(Fake::default());
        assert_eq!(
            fake.events[..4],
            ["connect", "gate false", "capture", "peers"]
        );
    }
    #[test]
    fn each_negative_case_starts_without_the_previous_client() {
        let fake = run(Fake::default());
        let steps: Vec<_> = fake
            .events
            .iter()
            .filter(|e| !e.starts_with("gate"))
            .skip_while(|e| *e != "logoff")
            .collect();
        assert_eq!(
            steps,
            [
                "logoff",
                "stop client",
                "attempt rogue",
                "stop client",
                "stop radius",
                "attempt radius-down",
                // Long enough for a wrong authorization to show before it is judged.
                "pause 15",
            ]
        );
    }
    #[test]
    fn a_refused_client_never_gets_the_gate_opened() {
        let fake = run(Fake {
            refuses_valid_client: true,
            ..Fake::default()
        });
        assert_eq!(failed(&fake), ["wired_eap_tls"]);
        assert!(fake
            .cases
            .contains(&("failed_auth_fail_closed".into(), true)));
        assert!(!fake.events.contains(&"gate true".to_string()));
    }
    #[test]
    fn a_wrong_authorization_fails_both_the_flag_and_the_data_plane() {
        for (fake, cases) in [
            (
                Fake {
                    ignores_logoff: true,
                    ..Fake::default()
                },
                ["logoff_authenticator", "logoff_data_plane"],
            ),
            (
                Fake {
                    accepts_rogue: true,
                    ..Fake::default()
                },
                ["untrusted_client_rejected", "untrusted_client_data_plane"],
            ),
            (
                Fake {
                    accepts_without_radius: true,
                    ..Fake::default()
                },
                ["radius_down_not_authorized", "radius_down_data_plane"],
            ),
        ] {
            assert_eq!(failed(&run(fake)), cases);
        }
    }
    #[test]
    fn a_denial_counts_only_with_proof_that_something_was_tried() {
        let fake = run(Fake {
            no_certificate_evidence: true,
            ..Fake::default()
        });
        assert_eq!(failed(&fake), ["untrusted_client_rejected"]);
        let fake = run(Fake {
            never_attempts: true,
            ..Fake::default()
        });
        assert_eq!(failed(&fake), ["radius_down_not_authorized"]);
        let fake = run(Fake {
            authenticator_dies: true,
            ..Fake::default()
        });
        assert_eq!(
            failed(&fake),
            [
                "logoff_authenticator",
                "untrusted_client_rejected",
                "radius_down_not_authorized"
            ]
        );
    }
    #[test]
    fn a_capture_without_the_expected_packets_is_not_evidence() {
        let fake = run(Fake {
            empty_capture: true,
            ..Fake::default()
        });
        assert_eq!(failed(&fake), ["packet_evidence"]);
    }
}
