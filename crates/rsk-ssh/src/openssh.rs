//! Locating the OpenSSH tools.
#[cfg(windows)]
use anyhow::anyhow;
use anyhow::Result;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::Command;

/// On Windows always use the built-in OpenSSH client. A PATH lookup can pick another build (for
/// example the one shipped with Git), which parses the quoted options differently.
pub(crate) fn openssh(name: &str) -> Result<Command> {
    #[cfg(windows)]
    return Ok(Command::new(system_openssh(
        std::env::var_os("SystemRoot"),
        name,
    )?));
    #[cfg(not(windows))]
    Ok(Command::new(name))
}
#[cfg(windows)]
fn system_openssh(root: Option<std::ffi::OsString>, name: &str) -> Result<PathBuf> {
    root.map(|root| {
        PathBuf::from(root)
            .join("System32")
            .join("OpenSSH")
            .join(format!("{name}.exe"))
    })
    .filter(|path| path.is_file())
    .ok_or_else(|| {
        anyhow!("Windows {name}.exe not found in System32\\OpenSSH. Install the OpenSSH Client optional feature.")
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn missing_system_openssh_is_an_error() {
        let empty = std::env::temp_dir().join(format!("rsk-noopenssh-{}", std::process::id()));
        let error = system_openssh(Some(empty.into()), "ssh").unwrap_err();
        assert!(error.to_string().contains("OpenSSH Client"), "{error}");
        assert!(system_openssh(None, "ssh").is_err());
    }

    #[test]
    fn every_tool_comes_from_system32_or_not_at_all() {
        let root = std::env::temp_dir().join(format!("rsk-tools-{}", std::process::id()));
        let dir = root.join("System32").join("OpenSSH");
        fs::create_dir_all(&dir).unwrap();
        for name in ["ssh", "sftp", "ssh-keygen", "ssh-keyscan"] {
            assert!(system_openssh(Some(root.clone().into()), name).is_err());
            let exe = dir.join(format!("{name}.exe"));
            fs::write(&exe, b"").unwrap();
            assert_eq!(
                system_openssh(Some(root.clone().into()), name).unwrap(),
                exe
            );
        }
        let _ = fs::remove_dir_all(&root);
    }
}
