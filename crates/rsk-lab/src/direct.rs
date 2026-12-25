//! Password and EAP-TLS checks against the RADIUS server itself.
use crate::{
    lab::Lab,
    system::{ns, tool_exists},
};
use anyhow::Result;
use rsk_core::{capture, capture_input, path_str, random_hex, Case, Status};
use std::fs;

impl Lab {
    pub(crate) fn direct(&mut self) -> Result<()> {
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
}
