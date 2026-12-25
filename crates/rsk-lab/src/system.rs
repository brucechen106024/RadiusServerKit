//! Running commands inside a namespace, and waiting for their effect.
use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

pub(crate) fn ns(net: &str, args: &[&str]) -> Command {
    let mut c = Command::new("ip");
    c.args(["netns", "exec", net]).args(args);
    c
}
pub(crate) fn tool_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|dir| dir.join(name).is_file()))
        .unwrap_or(false)
}
pub(crate) fn wait(test: impl Fn() -> bool, seconds: u64) -> bool {
    let until = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < until {
        if test() {
            return true;
        }
        thread::sleep(Duration::from_millis(400));
    }
    false
}
