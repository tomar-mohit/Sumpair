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
fn cli_applies_json_rules_file() {
    let csv = fixture("generic_csv/sample.csv");
    let rules_path =
        std::env::temp_dir().join(format!("sumpair-cli-rules-{}.json", std::process::id()));
    std::fs::write(
        &rules_path,
        r#"[{
            "rule_id": "salary",
            "match": { "type": "regex", "pattern": "SYNTHETIC SALARY", "on": "description" },
            "name": "Synthetic Employer",
            "label": "Salary",
            "category": "Income",
            "priority": 10,
            "source": "user"
        }]"#,
    )
    .expect("write rules file");
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .arg("--rules")
        .arg(&rules_path)
        .arg(&csv)
        .output()
        .expect("run sumpair with rules");
    let _ = std::fs::remove_file(&rules_path);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("\"category\": \"Income\""),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("\"category_source\": \"rule\""));
    assert!(stdout.contains("\"label\": \"Salary\""));
    assert!(!stdout.contains("sumpair-cli-rules"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("sumpair-cli-rules"));
}

#[test]
fn cli_invalid_rules_file_exits_1_without_output() {
    let csv = fixture("generic_csv/sample.csv");
    let rules_path =
        std::env::temp_dir().join(format!("sumpair-cli-bad-rules-{}.json", std::process::id()));
    std::fs::write(&rules_path, "not json").expect("write bad rules file");
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .arg("--rules")
        .arg(&rules_path)
        .arg(&csv)
        .output()
        .expect("run sumpair with bad rules");
    let _ = std::fs::remove_file(&rules_path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("JSON array of rule objects"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("sumpair-cli-bad-rules"));
}

#[test]
fn cli_exports_target_formats() {
    let csv = fixture("generic_csv/sample.csv");
    let hledger = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--format", "hledger"])
        .arg(&csv)
        .output()
        .expect("run sumpair hledger export");
    assert!(
        hledger.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&hledger.stderr)
    );
    let journal = String::from_utf8(hledger.stdout).unwrap();
    assert!(
        journal.contains("Assets:Generic CSV:Imported account"),
        "journal: {journal}"
    );
    assert!(journal.contains("Expenses:"), "journal: {journal}");
    assert!(!journal.contains("sample.csv"));
    assert!(!journal.contains("account_key"));

    let actual = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--format", "actual"])
        .arg(&csv)
        .output()
        .expect("run sumpair Actual export");
    assert!(
        actual.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    let actual_stdout = String::from_utf8(actual.stdout).unwrap();
    assert!(!actual_stdout.contains("sample.csv"));
    assert!(!actual_stdout.contains("account_key"));
    let value: Value = serde_json::from_str(&actual_stdout).unwrap();
    assert_eq!(value.as_array().unwrap().len(), 3);
    for transaction in value.as_array().unwrap() {
        assert!(transaction["imported_id"].is_string());
        assert!(transaction["amount"].is_i64());
        assert!(transaction["cleared"].is_boolean());
    }

    let firefly = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--format", "firefly"])
        .arg(&csv)
        .output()
        .expect("run sumpair Firefly export");
    assert!(firefly.status.success());
    let firefly_value: Value = serde_json::from_slice(&firefly.stdout).unwrap();
    assert_eq!(firefly_value.as_array().unwrap().len(), 3);
    assert_eq!(
        firefly_value[0]["transactions"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn cli_applies_target_map_and_rejects_bad_map() {
    let csv = fixture("generic_csv/sample.csv");
    let map_path = std::env::temp_dir().join(format!(
        "sumpair-cli-target-map-{}.json",
        std::process::id()
    ));
    std::fs::write(
        &map_path,
        r#"{"accounts":{"Imported account":"Assets:Test:Bank"}}"#,
    )
    .expect("write target map");
    let output = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--format", "hledger", "--target-map"])
        .arg(&map_path)
        .arg(&csv)
        .output()
        .expect("run sumpair with target map");
    let _ = std::fs::remove_file(&map_path);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let journal = String::from_utf8(output.stdout).unwrap();
    assert!(journal.contains("Assets:Test:Bank"), "journal: {journal}");
    assert!(!journal.contains("sumpair-cli-target-map"));

    let bad_path =
        std::env::temp_dir().join(format!("sumpair-cli-bad-map-{}.json", std::process::id()));
    std::fs::write(&bad_path, "not json").expect("write bad target map");
    let bad = Command::new(env!("CARGO_BIN_EXE_sumpair"))
        .args(["--format", "hledger", "--target-map"])
        .arg(&bad_path)
        .arg(&csv)
        .output()
        .expect("run sumpair with bad target map");
    let _ = std::fs::remove_file(&bad_path);
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
    let stderr = String::from_utf8(bad.stderr).unwrap();
    assert!(
        stderr.contains("target map must be a JSON object"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("sumpair-cli-bad-map"));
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
