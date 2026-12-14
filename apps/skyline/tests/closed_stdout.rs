use std::process::Command;

#[test]
fn closed_stdout_is_no_crash() {
    let config = std::env::temp_dir().join(format!("skyline-closed-stdout-{}", std::process::id()));
    std::fs::create_dir_all(config.join("skyline")).unwrap();
    std::fs::write(config.join("skyline").join("settings"), "crash_reports = false\n").unwrap();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_skyline"))
        .arg("--version")
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_STATE_HOME", &config)
        .stdout(writer)
        .status()
        .unwrap();
    std::fs::remove_dir_all(&config).unwrap();
    assert!(status.success(), "{status}");
}
