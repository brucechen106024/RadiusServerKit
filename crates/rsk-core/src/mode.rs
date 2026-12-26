//! How the server is exposed: `general` serves the LAN, `developer` only the server itself.
use anyhow::{bail, Result};
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    General,
    Developer,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "general" => Ok(Self::General),
            "developer" => Ok(Self::Developer),
            _ => bail!("Unknown mode"),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Developer => "developer",
        }
    }
    /// Anything unclear is `Developer`: the mode that does not listen on the network.
    pub fn read(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| Self::parse(s.trim()).ok())
            .unwrap_or(Self::Developer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn the_two_modes_round_trip_and_nothing_else_parses() {
        for (mode, name) in [(Mode::General, "general"), (Mode::Developer, "developer")] {
            assert_eq!(mode.as_str(), name);
            assert_eq!(Mode::parse(name).unwrap(), mode);
        }
        assert!(Mode::parse("General").is_err());
        assert!(Mode::parse("").is_err());
    }
    #[test]
    fn an_unreadable_or_unknown_mode_is_developer() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("mode");
        assert_eq!(Mode::read(&file), Mode::Developer, "missing file");
        assert_eq!(Mode::read(dir.path()), Mode::Developer, "not a file");
        std::fs::write(&file, "public\n").unwrap();
        assert_eq!(Mode::read(&file), Mode::Developer, "unknown content");
        // A shell writes the file, so the line ending is not part of the name.
        std::fs::write(&file, "general\n").unwrap();
        assert_eq!(Mode::read(&file), Mode::General);
    }
}
