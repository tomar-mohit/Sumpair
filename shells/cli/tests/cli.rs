use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn fixture(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(relative)
}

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

#[test]
fn cli_runs_pipeline_and_applies_inclusive_date_window() {
    let csv = fixture("generic_csv/sample.csv");
    let hdfc = fixture("hdfc_savings/sample.pdf");
    let icici = fixture("icici_savings/sample.pdf");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_sumpair"))
            .args(["--from", "2026-06-02", "--to", "2026-06-11"])
            .arg(&csv)
            .arg(&hdfc)
            .arg(&icici)
            .output()
            .expect("run sumpair pipeline")
    };

    let first = run();
    assert!(
        first.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let stderr = String::from_utf8(first.stderr.clone()).unwrap();
    assert!(
        stderr.contains("warning: input-1: pairing_disabled:"),
        "stderr: {stderr}"
    );
    let second = run();
    assert_eq!(second.status.code(), Some(0));
    assert_eq!(second.stdout, first.stdout);

    let stdout = String::from_utf8(first.stdout).unwrap();
    for forbidden in ["sample.csv", "sample.pdf", "fixtures", "account_key"] {
        assert!(!stdout.contains(forbidden), "stdout leaked {forbidden}");
    }
    assert!(stdout.contains("Imported account"));
    let value: Value = serde_json::from_str(&stdout).unwrap();
    let rows = value.as_array().unwrap();
    assert_eq!(rows.len(), 10);
    for row in rows {
        let date = row["date"].as_str().unwrap();
        assert!(("2026-06-02"..="2026-06-11").contains(&date));
        assert!(row.get("account_key").is_none());
        assert!(row["source_file_sha256"].is_string());
        assert!(row.get("refs").is_some());
    }
}

#[test]
fn cli_writes_csv_to_output_file() {
    let csv_input = fixture("generic_csv/sample.csv");
    let output_path =
        std::env::temp_dir().join(format!("sumpair-cli-test-{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&output_path);
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--format", "csv", "--session-id", "session-file"])
        .arg("--output")
        .arg(&output_path)
        .arg(&csv_input)
        .output()
        .expect("run sumpair CSV export");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let csv = std::fs::read_to_string(&output_path).expect("read CSV export");
    let _ = std::fs::remove_file(&output_path);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].starts_with("id,schema_version,session_id,date,"));
    assert!(lines[1].contains("session-file"));
    assert!(!csv.contains("sample.csv"));
    assert!(!csv.contains("account_key"));
}

#[test]
fn cli_invalid_date_window_exits_2_without_output() {
    let csv = fixture("generic_csv/sample.csv");
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--from", "2026-02-30"])
        .arg(&csv)
        .output()
        .expect("run sumpair with invalid date");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("invalid from date"), "stderr: {stderr}");
    assert!(!stderr.contains("sample.csv"));
}

#[test]
fn cli_missing_input_exits_1_without_output() {
    let missing =
        std::env::temp_dir().join(format!("sumpair-missing-input-{}.csv", std::process::id()));
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .arg(&missing)
        .output()
        .expect("run sumpair with missing input");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("input 1: cannot read file"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("sumpair-missing-input"));
}
