//! OpenSSH adapter. SSH implementation is delegated to the OS tool, not reimplemented.
mod client;
mod enroll;
mod hostkey;
mod openssh;
mod sudo;
mod transfer;
pub use client::Ssh;
pub use sudo::{sudo_command, sudo_failure};
pub use transfer::{assert_remote_path, Stage};
