//! Running the external certificate tools.
use anyhow::Result;
use rsk_core::capture;
use std::process::Command;

pub(crate) fn tool(program: &str, args: &[&str]) -> Result<()> {
    capture(Command::new(program).args(args))?.ensure(program)?;
    Ok(())
}
