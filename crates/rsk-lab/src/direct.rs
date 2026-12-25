//! Password and EAP-TLS checks against the RADIUS server itself.
use crate::{
    lab::Lab,
    system::{ns, tool_exists},
};
use anyhow::Result;
use rsk_core::{capture, capture_input, path_str, random_hex, Case, Status};
use std::fs;

fn access_request(password: &str) -> String {
    format!(
        "User-Name = \"lab-user\"\nUser-Password = \"{password}\"\nMessage-Authenticator = 0x00\n"
    )
}
fn eap_succeeded(exit_code: i32, output: &str) -> bool {
    exit_code == 0 && output.contains("SUCCESS")
}

impl Lab {
    pub(crate) fn direct(&mut self) -> Result<()> {
        for (name, pw, expect) in [
            ("valid_password", self.password.clone(), "Access-Accept"),
            ("invalid_password", random_hex(16), "Access-Reject"),
        ] {
            let payload = access_request(&pw);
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
                        path_str(&secret)?,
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
                    path_str(&cfg)?,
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
                eap_succeeded(out.exit_code, &out.stdout),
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_access_request_asks_for_message_authentication() {
        let request = access_request("pw1");
        assert!(request.contains("User-Name = \"lab-user\"\n"));
        assert!(request.contains("User-Password = \"pw1\"\n"));
        assert!(request.contains("Message-Authenticator = 0x00\n"));
    }
    #[test]
    fn eap_success_needs_both_the_exit_status_and_the_verdict() {
        assert!(eap_succeeded(0, "...\nSUCCESS\n"));
        assert!(!eap_succeeded(1, "SUCCESS"));
        assert!(!eap_succeeded(0, "FAILURE"));
    }
}
