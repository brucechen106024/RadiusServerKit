//! Running the external certificate tools.
use anyhow::Result;
use rsk_core::capture;
use std::process::Command;

pub(crate) fn tool(program: &str, args: &[&str]) -> Result<()> {
    capture(Command::new(program).args(args))?.ensure(program)?;
    Ok(())
}
/// Extensions of an issued leaf certificate. Requester extensions are never copied.
pub(crate) fn leaf_extensions(eku: &str, dns: Option<&str>) -> String {
    let san = dns
        .map(|d| format!("subjectAltName=DNS:{d}\n"))
        .unwrap_or_default();
    format!("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage={eku}\n{san}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsk_core::testing::shell;

    #[test]
    fn leaf_certificates_are_never_cas() {
        let server = leaf_extensions("serverAuth", Some("radius"));
        assert!(server.starts_with("basicConstraints=critical,CA:FALSE\n"));
        assert!(server.ends_with("extendedKeyUsage=serverAuth\nsubjectAltName=DNS:radius\n"));
        assert!(!leaf_extensions("clientAuth", None).contains("subjectAltName"));
    }
    #[test]
    fn a_failing_tool_is_an_error() {
        let cmd = shell("exit 2", "exit 2");
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert!(tool(cmd.get_program().to_str().unwrap(), &args).is_err());
    }
}
