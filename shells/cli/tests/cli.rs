use std::process::Command;

#[test]
fn version_reports_cli_and_core_schema() {
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .arg("--version")
        .output()
        .expect("run sumpair --version");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with("sumpair "), "stdout: {stdout}");
    assert!(stdout.contains("core "), "stdout: {stdout}");
    assert!(stdout.contains("schema 1"), "stdout: {stdout}");
}

#[test]
fn unknown_argument_exits_with_code_2() {
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .arg("--nope")
        .output()
        .expect("run sumpair --nope");
    assert_eq!(output.status.code(), Some(2));
}
