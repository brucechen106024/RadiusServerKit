//! OpenSSH adapter. SSH implementation is delegated to the OS tool, not reimplemented.
mod client;
mod enroll;
mod hostkey;
mod openssh;
mod remote;
mod sudo;
mod transfer;
pub use client::Ssh;
pub use enroll::{offered_fingerprint, ASKPASS_SECRET};
pub use remote::{staging, Remote, Stage};
pub use sudo::{sudo_command, sudo_failure};
pub use transfer::assert_remote_path;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
