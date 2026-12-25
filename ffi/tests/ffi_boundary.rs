use std::ffi::CString;
use std::path::PathBuf;

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use sumpair_core::store::MemoryStore;
use sumpair_core::{ENGINE_VERSION, RULE_VERSION, SCHEMA_VERSION};
use sumpair_ffi::{
    Engine, SUMPAIR_FFI_API_VERSION, sumpair_ffi_api_version, sumpair_ffi_call, sumpair_ffi_free,
    sumpair_ffi_new, sumpair_ffi_string_free,
};

fn fixture(relative: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures")
        .join(relative);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn engine() -> Engine {
    Engine::from_store(Box::new(MemoryStore::with_install_salt([5u8; 32]))).unwrap()
}

fn call(engine: &mut Engine, request: Value) -> Value {
    serde_json::from_str(&engine.call_json(&request.to_string())).unwrap()
}

fn result(response: &Value) -> &Value {
    assert_eq!(response["ok"], true, "expected success: {response}");
    response
        .get("result")
        .expect("success response missing result")
}

fn error_code(response: &Value) -> &str {
    assert_eq!(response["ok"], false, "expected failure: {response}");
    assert!(response.get("result").is_none());
    response["error"]["code"].as_str().unwrap()
}

fn import_request(session_id: &str, bytes: &[u8], password: Option<&str>) -> Value {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut request = json!({
        "op": "import",
        "session_id": session_id,
        "created_at": "2026-12-25T00:00:00Z",
        "app_version": "test-app",
        "notes": "ffi test",
        "inputs": [{
            "format": "csv",
            "bytes_base64": encoded,
            "source_file_label": "Synthetic CSV",
            "account_label": "CSV account"
        }]
    });
    if let Some(password) = password {
        request["inputs"][0]["password"] = json!(password);
    }
    request
}

#[test]
fn version_and_session_ops_use_the_json_envelope() {
    let mut engine = engine();
    let version = call(&mut engine, json!({"op": "version"}));
    assert_eq!(
        result(&version)["ffi_api_version"],
        json!(SUMPAIR_FFI_API_VERSION)
    );
    assert_eq!(result(&version)["engine_version"], json!(ENGINE_VERSION));
    assert_eq!(result(&version)["rule_version"], json!(RULE_VERSION));
    assert_eq!(result(&version)["schema_version"], json!(SCHEMA_VERSION));

    let csv = fixture("generic_csv/sample.csv");
    let raw = engine.call_json(&import_request("s1", &csv, Some("SECRET-PASSWORD")).to_string());
    assert!(!raw.contains("SECRET-PASSWORD"));
    assert!(!raw.contains("\"account_key\""));
    let imported: Value = serde_json::from_str(&raw).unwrap();
    let view = result(&imported);
    assert_eq!(view["session"]["session_id"], "s1");
    assert_eq!(view["session"]["status"], "imported");
    assert_eq!(view["session"]["rows_in"], 3);
    assert_eq!(view["session"]["rows_out"], 3);
    assert_eq!(view["session"]["inputs"][0]["id"], "input-1");
    assert_eq!(view["session"]["inputs"][0]["label"], "Synthetic CSV");
    assert_eq!(view["session"]["inputs"][0]["sha256"], sha256_hex(&csv));
    let rows = view["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert!(row.get("account_key").is_none());
        assert_eq!(row["session_id"], "s1");
    }

    let listing = call(&mut engine, json!({"op": "list_sessions"}));
    let sessions = result(&listing).as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0], view["session"]);

    let fetched = call(
        &mut engine,
        json!({"op": "get_session", "session_id": "s1"}),
    );
    assert_eq!(result(&fetched), view);
    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "get_session", "session_id": "missing"})
        )),
        "session_not_found"
    );

    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "set_session_status", "session_id": "s1", "status": "bogus"})
        )),
        "invalid_status"
    );
    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "set_session_status", "session_id": "s1", "status": "committed"})
        )),
        "invalid_transition"
    );
    let reviewed = call(
        &mut engine,
        json!({"op": "set_session_status", "session_id": "s1", "status": "reviewed"}),
    );
    assert_eq!(result(&reviewed)["status"], "reviewed");
    let committed = call(
        &mut engine,
        json!({"op": "set_session_status", "session_id": "s1", "status": "committed"}),
    );
    assert_eq!(result(&committed)["status"], "committed");

    let ledger = call(&mut engine, json!({"op": "ledger_rows"}));
    let rows = result(&ledger).as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.get("account_key").is_none()));
    let edited_row_id = rows[0]["id"].as_str().unwrap().to_string();
    let edit = call(
        &mut engine,
        json!({
            "op": "apply_edit",
            "edit": {
                "edit_id": "edit-1",
                "row_id": edited_row_id,
                "label": "Edited label",
                "category": "Custom",
                "payee": "Edited payee"
            }
        }),
    );
    assert_eq!(result(&edit), &Value::Null);
    let fetched = call(
        &mut engine,
        json!({"op": "get_session", "session_id": "s1"}),
    );
    let edited = result(&fetched)["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == edited_row_id.as_str())
        .unwrap();
    assert_eq!(edited["label"], "Edited label");
    assert_eq!(edited["category"], "Custom");
    assert_eq!(edited["category_source"], "user");
    assert_eq!(edited["payee"], "Edited payee");
    assert_eq!(edited["edited"], true);
    let edits = call(&mut engine, json!({"op": "list_edits"}));
    assert_eq!(result(&edits).as_array().unwrap().len(), 1);
    let orphans = call(&mut engine, json!({"op": "orphaned_edits"}));
    assert_eq!(result(&orphans).as_array().unwrap().len(), 0);

    let export = call(
        &mut engine,
        json!({"op": "export", "format": "json", "provenance": "full"}),
    );
    let rendered = result(&export).as_str().unwrap();
    assert!(!rendered.contains("SECRET-PASSWORD"));
    assert!(!rendered.contains("\"account_key\""));
    let exported: Value = serde_json::from_str(rendered).unwrap();
    for row in exported.as_array().unwrap() {
        assert_eq!(row["source_file_sha256"], sha256_hex(&csv));
        assert!(row.get("account_key").is_none());
    }
    assert!(rendered.contains("Edited label"));
    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "export", "format": "unknown"})
        )),
        "invalid_request"
    );

    let account = call(
        &mut engine,
        json!({
            "op": "put_account",
            "account": {
                "account_id": "acct-1",
                "display_name": "Test account",
                "kind": "bank_savings",
                "institution": "Synthetic Bank",
                "currency": "INR"
            }
        }),
    );
    assert_eq!(result(&account), &Value::Null);
    let accounts = call(&mut engine, json!({"op": "list_accounts"}));
    assert_eq!(result(&accounts).as_array().unwrap().len(), 1);
    assert_eq!(result(&accounts)[0]["display_name"], "Test account");

    let rule = call(
        &mut engine,
        json!({
            "op": "put_rule",
            "rule": {
                "rule_id": "shop-rule",
                "match": {"type": "regex", "pattern": "SYNTHETIC SHOP", "on": "description"},
                "name": "Synthetic Shop",
                "label": "Synthetic Shop",
                "category": "Groceries",
                "priority": 10,
                "source": "user"
            }
        }),
    );
    assert_eq!(result(&rule), &Value::Null);
    let rules = call(&mut engine, json!({"op": "list_rules"}));
    assert_eq!(result(&rules).as_array().unwrap().len(), 1);
    let missing_rule = call(
        &mut engine,
        json!({"op": "delete_rule", "rule_id": "missing"}),
    );
    assert_eq!(error_code(&missing_rule), "rule_not_found");

    let deleted = call(
        &mut engine,
        json!({"op": "delete_session", "session_id": "s1"}),
    );
    assert_eq!(result(&deleted), &Value::Null);
    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "get_session", "session_id": "s1"})
        )),
        "session_not_found"
    );
    let orphans = call(&mut engine, json!({"op": "orphaned_edits"}));
    assert_eq!(result(&orphans).as_array().unwrap().len(), 1);
}

#[test]
fn malformed_requests_fail_with_sanitized_error_envelopes() {
    let mut engine = engine();
    let cases = [
        ("not json", "invalid_request"),
        ("[]", "invalid_request"),
        (r#"{"op":42}"#, "invalid_request"),
        (r#"{"op":"versions"}"#, "unknown_op"),
    ];
    for (request, expected) in cases {
        let response = engine.call_json(request);
        assert!(!response.contains("\"result\""));
        let parsed: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(error_code(&parsed), expected);
        assert!(
            !parsed["error"]["message"].as_str().unwrap().is_empty(),
            "{response}"
        );
    }
    let missing = call(&mut engine, json!({}));
    assert_eq!(error_code(&missing), "invalid_request");

    let no_inputs = call(
        &mut engine,
        json!({"op": "import", "session_id": "s-empty", "inputs": []}),
    );
    assert_eq!(error_code(&no_inputs), "no_inputs");

    let bad_base64 = call(
        &mut engine,
        json!({
            "op": "import",
            "session_id": "s-b64",
            "inputs": [{
                "format": "csv",
                "bytes_base64": "%%%",
                "account_label": "CSV account"
            }]
        }),
    );
    assert_eq!(error_code(&bad_base64), "invalid_base64");

    let bad_format = call(
        &mut engine,
        json!({
            "op": "import",
            "session_id": "s-format",
            "inputs": [{
                "format": "exe",
                "bytes_base64": base64::engine::general_purpose::STANDARD.encode(b"data"),
                "account_label": "CSV account"
            }]
        }),
    );
    assert_eq!(error_code(&bad_format), "invalid_format");

    let encoded = base64::engine::general_purpose::STANDARD.encode([0xFFu8, 0xFE]);
    let pipeline_error = call(
        &mut engine,
        json!({
            "op": "import",
            "session_id": "s-pipeline",
            "inputs": [{
                "format": "csv",
                "bytes_base64": encoded,
                "password": "SECRET-PASSWORD",
                "account_label": "CSV account"
            }]
        }),
    );
    assert_eq!(error_code(&pipeline_error), "pipeline_error");
    let rendered = serde_json::to_string(&pipeline_error).unwrap();
    assert!(!rendered.contains("SECRET-PASSWORD"));

    let created = call(
        &mut engine,
        import_request("s1", &fixture("generic_csv/sample.csv"), None),
    );
    assert_eq!(result(&created)["session"]["session_id"], "s1");
    let duplicate = call(
        &mut engine,
        import_request("s1", &fixture("generic_csv/sample.csv"), None),
    );
    assert_eq!(error_code(&duplicate), "session_exists");
    assert_eq!(
        error_code(&call(&mut engine, json!({"op": "get_session"}))),
        "invalid_request"
    );
    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "put_rule", "rule": {"rule_id": "missing-fields"}})
        )),
        "invalid_request"
    );
    assert_eq!(
        error_code(&call(
            &mut engine,
            json!({"op": "apply_edit", "edit": {"edit_id": "e1", "row_id": "missing", "label": "x"}})
        )),
        "row_not_found"
    );
}

#[test]
fn c_abi_round_trip_and_string_ownership() {
    unsafe fn take_string(text: *mut std::os::raw::c_char) -> String {
        assert!(!text.is_null());
        let value = unsafe { std::ffi::CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned();
        unsafe { sumpair_ffi_string_free(text) };
        value
    }

    unsafe {
        assert_eq!(sumpair_ffi_api_version(), SUMPAIR_FFI_API_VERSION);
        let request = CString::new(r#"{"op":"version"}"#).unwrap();

        let null_handle = sumpair_ffi_call(std::ptr::null_mut(), request.as_ptr());
        let response = take_string(null_handle);
        let parsed: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(error_code(&parsed), "null_handle");

        let handle = sumpair_ffi_new();
        assert!(!handle.is_null());
        let null_request = sumpair_ffi_call(handle, std::ptr::null());
        let response = take_string(null_request);
        let parsed: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(error_code(&parsed), "invalid_argument");

        let response = sumpair_ffi_call(handle, request.as_ptr());
        let response = take_string(response);
        let parsed: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(parsed["ok"], true);
        assert_eq!(
            parsed["result"]["ffi_api_version"],
            json!(SUMPAIR_FFI_API_VERSION)
        );
        sumpair_ffi_free(handle);
        sumpair_ffi_free(std::ptr::null_mut());
        sumpair_ffi_string_free(std::ptr::null_mut());
    }
}
