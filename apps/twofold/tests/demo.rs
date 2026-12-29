//! Opens every change of the demo for real: pages, pictures and two running games.

use std::process::Command;

#[test]
#[ignore = "needs a graphics card and the Chromium library"]
fn every_kind_of_change_opens() {
    let out = Command::new(env!("CARGO_BIN_EXE_twofold")).args(["--check", "--demo"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(said.lines().filter(|l| l.starts_with("OK")).count(), 5, "{said}");
}
