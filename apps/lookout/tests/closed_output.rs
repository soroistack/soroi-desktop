use std::process::Command;

#[test]
fn closed_output_is_no_crash() {
    let config = std::env::temp_dir().join(format!("lookout-closed-stdout-{}", std::process::id()));
    std::fs::create_dir_all(config.join("lookout")).unwrap();
    std::fs::write(config.join("lookout").join("settings"), "crash_reports = false\n").unwrap();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let run = |arg: &str| {
        Command::new(env!("CARGO_BIN_EXE_lookout"))
            .arg(arg)
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_STATE_HOME", &config)
            .stdout(writer.try_clone().unwrap())
            .stderr(writer.try_clone().unwrap())
            .status()
            .unwrap()
    };
    let (list, unknown) = (run("--list"), run("--bogus"));
    std::fs::remove_dir_all(&config).unwrap();
    assert!(list.success(), "{list}");
    assert_eq!(unknown.code(), Some(2), "{unknown}");
}
