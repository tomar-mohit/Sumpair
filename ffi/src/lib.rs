//! JSON-over-C FFI boundary for Sumpair (D-006, D-012, D-028).
//!
//! Shells (Android/JNI first, later iOS/WASM/desktop) speak a versioned JSON request/response
//! envelope while the Rust core owns all parsing, reconciliation, storage rules, and privacy
//! projections ([`sumpair_core::service::Service`]). This crate adds no accounting logic.
//!
//! Envelope:
//! - request: `{"op":"<name>", ...op-specific params}`
//! - success: `{"ok":true,"result":<value>}`
//! - failure: `{"ok":false,"error":{"code":"<machine_code>","message":"<display text>"}}`
//!
//! Privacy: `account_key` values are never accepted or returned across this boundary; rows and
//! session summaries come from `Service`'s redacted views. Raw filenames/paths are never accepted
//! (only caller-sanitized `source_file_label`, D-023). Transient passwords may be passed for PDF
//! import but are never stored, logged, or echoed in responses/errors.
//!
//! C ABI (see `include/sumpair_ffi.h`): opaque [`SumpairHandle`], panic-safe entry points, and
//! `sumpair_ffi_string_free` for every string returned by the library. `sumpair-ffi` intentionally
//! does not opt into the workspace `unsafe_code = "forbid"` lint because C ABI exports require
//! pointer handling; unsafe blocks are limited to this module's boundary functions.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use sumpair_core::adapter::FileFormat;
use sumpair_core::enrich::Rule;
use sumpair_core::reconcile::ReconcileConfig;
use sumpair_core::service::{
    ExportLedgerRequest, ImportFile, ImportRequest, Service, ServiceError,
};
use sumpair_core::store::{Account, RowEdit, SessionStatus, Store, StoreError};
use sumpair_core::{ENGINE_VERSION, RULE_VERSION, SCHEMA_VERSION};

/// Monotonic FFI envelope/API version; bump on incompatible envelope or ABI changes.
pub const SUMPAIR_FFI_API_VERSION: u32 = 1;

/// Safe shell-independent driver over [`Service`] using the JSON envelope.
///
/// This wrapper is used by native shells (via the C ABI below) and by WASM/other Rust bindings
/// that call [`Engine::call_json`] directly.
pub struct Engine {
    service: Service,
}

impl Engine {
    /// Engine over a fresh in-memory store (no persistence across process restarts).
    pub fn new() -> Result<Self, ServiceError> {
        Ok(Self {
            service: Service::memory()?,
        })
    }

    /// Wrap an existing [`Service`] (e.g. one backed by a persistent store in a future phase).
    pub fn from_service(service: Service) -> Self {
        Self { service }
    }

    /// Wrap a store implementation; generates an install salt if the store has none.
    pub fn from_store(store: Box<dyn Store>) -> Result<Self, ServiceError> {
        Ok(Self {
            service: Service::new(store)?,
        })
    }

    /// Handle one JSON request and return one JSON response. Never panics on malformed input.
    pub fn call_json(&mut self, request: &str) -> String {
        match self.dispatch(request) {
            Ok(result) => success_response(result),
            Err(error) => failure_response(error.code, &error.message),
        }
    }

    fn dispatch(&mut self, request: &str) -> Result<Value, FfiError> {
        let mut request: Value =
            serde_json::from_str(request).map_err(FfiError::invalid_request)?;
        let object = request
            .as_object_mut()
            .ok_or_else(|| FfiError::new("invalid_request", "request must be a JSON object"))?;
        let op = object
            .remove("op")
            .ok_or_else(|| FfiError::new("invalid_request", "request is missing `op`"))?;
        let op = op
            .as_str()
            .ok_or_else(|| FfiError::new("invalid_request", "`op` must be a string"))?;
        let op = op.to_string();

        match op.as_str() {
            "version" => Ok(json!({
                "ffi_api_version": SUMPAIR_FFI_API_VERSION,
                "engine_version": ENGINE_VERSION,
                "rule_version": RULE_VERSION,
                "schema_version": SCHEMA_VERSION,
            })),
            "import" => {
                let params: FfiImportParams = parse_params(request)?;
                let view = self
                    .service
                    .import(params.into_request()?)
                    .map_err(FfiError::from_service)?;
                to_result(view)
            }
            "get_session" => {
                let params: SessionIdParams = parse_params(request)?;
                let view = self
                    .service
                    .get_session(&params.session_id)
                    .map_err(FfiError::from_service)?;
                to_result(view)
            }
            "list_sessions" => {
                let sessions = self
                    .service
                    .list_sessions()
                    .map_err(FfiError::from_service)?;
                to_result(sessions)
            }
            "set_session_status" => {
                let params: SetStatusParams = parse_params(request)?;
                let status = SessionStatus::parse(&params.status).ok_or_else(|| {
                    FfiError::new(
                        "invalid_status",
                        "unknown session status; expected imported, reviewed, committed, or undone",
                    )
                })?;
                let summary = self
                    .service
                    .set_session_status(&params.session_id, status)
                    .map_err(FfiError::from_service)?;
                to_result(summary)
            }
            "delete_session" => {
                let params: SessionIdParams = parse_params(request)?;
                self.service
                    .delete_session(&params.session_id)
                    .map_err(FfiError::from_service)?;
                Ok(Value::Null)
            }
            "apply_edit" => {
                let params: ApplyEditParams = parse_params(request)?;
                self.service
                    .apply_edit(params.edit)
                    .map_err(FfiError::from_service)?;
                Ok(Value::Null)
            }
            "list_edits" => {
                let edits = self.service.list_edits().map_err(FfiError::from_service)?;
                to_result(edits)
            }
            "orphaned_edits" => {
                let edits = self
                    .service
                    .orphaned_edits()
                    .map_err(FfiError::from_service)?;
                to_result(edits)
            }
            "ledger_rows" => {
                let rows = self.service.ledger_rows().map_err(FfiError::from_service)?;
                to_result(rows)
            }
            "put_account" => {
                let params: PutAccountParams = parse_params(request)?;
                self.service
                    .put_account(params.account)
                    .map_err(FfiError::from_service)?;
                Ok(Value::Null)
            }
            "list_accounts" => {
                let accounts = self
                    .service
                    .list_accounts()
                    .map_err(FfiError::from_service)?;
                to_result(accounts)
            }
            "put_rule" => {
                let params: PutRuleParams = parse_params(request)?;
                self.service
                    .put_rule(params.rule)
                    .map_err(FfiError::from_service)?;
                Ok(Value::Null)
            }
            "delete_rule" => {
                let params: RuleIdParams = parse_params(request)?;
                self.service
                    .delete_rule(&params.rule_id)
                    .map_err(FfiError::from_service)?;
                Ok(Value::Null)
            }
            "list_rules" => {
                let rules = self.service.list_rules().map_err(FfiError::from_service)?;
                to_result(rules)
            }
            "export" => {
                let params: ExportLedgerRequest = parse_params(request)?;
                let rendered = self
                    .service
                    .export_ledger(params)
                    .map_err(FfiError::from_service)?;
                Ok(Value::String(rendered))
            }
            _ => Err(FfiError::new("unknown_op", "unknown operation")),
        }
    }
}

#[derive(Debug)]
struct FfiError {
    code: &'static str,
    message: String,
}

impl FfiError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn invalid_request(error: serde_json::Error) -> Self {
        Self {
            code: "invalid_request",
            message: error.to_string(),
        }
    }

    fn from_service(error: ServiceError) -> Self {
        let code = match &error {
            ServiceError::NoInputs => "no_inputs",
            ServiceError::Pipeline(_) => "pipeline_error",
            ServiceError::Export(_) => "export_error",
            ServiceError::Target(_) => "target_error",
            ServiceError::Salt(_) => "random_error",
            ServiceError::Store(store) => match store {
                StoreError::SessionExists { .. } => "session_exists",
                StoreError::SessionNotFound { .. } => "session_not_found",
                StoreError::InvalidInitialStatus { .. } | StoreError::InvalidTransition { .. } => {
                    "invalid_transition"
                }
                StoreError::RowNotFound { .. } => "row_not_found",
                StoreError::DuplicateEdit { .. } => "duplicate_edit",
                StoreError::EmptyEdit { .. } => "empty_edit",
                StoreError::AccountNotFound { .. } => "account_not_found",
                StoreError::AccountKeyConflict => "account_key_conflict",
                StoreError::RuleNotFound { .. } => "rule_not_found",
                StoreError::Storage { .. } => "storage_error",
            },
        };
        Self {
            code,
            message: error.to_string(),
        }
    }
}

#[derive(Deserialize)]
struct FfiImportParams {
    session_id: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    app_version: String,
    #[serde(default)]
    notes: String,
    inputs: Vec<FfiImportInput>,
    #[serde(default)]
    reconcile: ReconcileConfig,
}

#[derive(Deserialize)]
struct FfiImportInput {
    format: String,
    bytes_base64: String,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    source_file_label: Option<String>,
    account_label: String,
}

impl FfiImportParams {
    fn into_request(self) -> Result<ImportRequest, FfiError> {
        let inputs = self
            .inputs
            .into_iter()
            .map(|input| {
                let format = FileFormat::parse(&input.format).ok_or_else(|| {
                    FfiError::new(
                        "invalid_format",
                        "unknown input format; expected csv, pdf, or xlsx",
                    )
                })?;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(input.bytes_base64.as_bytes())
                    .map_err(|_| {
                        FfiError::new("invalid_base64", "input bytes_base64 is not valid base64")
                    })?;
                Ok(ImportFile {
                    format,
                    bytes,
                    password: input.password,
                    source_file_label: input.source_file_label,
                    account_label: input.account_label,
                })
            })
            .collect::<Result<Vec<_>, FfiError>>()?;
        Ok(ImportRequest {
            session_id: self.session_id,
            created_at: self.created_at,
            app_version: self.app_version,
            notes: self.notes,
            inputs,
            reconcile: self.reconcile,
        })
    }
}

#[derive(Deserialize)]
struct SessionIdParams {
    session_id: String,
}

#[derive(Deserialize)]
struct SetStatusParams {
    session_id: String,
    status: String,
}

#[derive(Deserialize)]
struct ApplyEditParams {
    edit: RowEdit,
}

#[derive(Deserialize)]
struct PutAccountParams {
    account: Account,
}

#[derive(Deserialize)]
struct PutRuleParams {
    rule: Rule,
}

#[derive(Deserialize)]
struct RuleIdParams {
    rule_id: String,
}

fn parse_params<T: DeserializeOwned>(value: Value) -> Result<T, FfiError> {
    serde_json::from_value(value).map_err(FfiError::invalid_request)
}

fn to_result<T: Serialize>(value: T) -> Result<Value, FfiError> {
    serde_json::to_value(value)
        .map_err(|_| FfiError::new("internal_error", "failed to encode result"))
}

#[derive(Serialize)]
struct Response<'a> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErrorBody<'a>>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
}

fn success_response(result: Value) -> String {
    serde_json::to_string(&Response {
        ok: true,
        result: Some(result),
        error: None,
    })
    .unwrap_or_else(|_| "{\"ok\":true,\"result\":null}".to_string())
}

fn failure_response(code: &str, message: &str) -> String {
    serde_json::to_string(&Response {
        ok: false,
        result: None,
        error: Some(ErrorBody { code, message }),
    })
    .unwrap_or_else(|_| {
        "{\"ok\":false,\"error\":{\"code\":\"internal_error\",\"message\":\"failed to encode response\"}}"
            .to_string()
    })
}

/// Opaque engine handle owned by the calling shell; free with [`sumpair_ffi_free`].
pub struct SumpairHandle {
    engine: Mutex<Engine>,
}

/// Return the FFI envelope/API version compiled into this library.
#[unsafe(no_mangle)]
pub extern "C" fn sumpair_ffi_api_version() -> u32 {
    SUMPAIR_FFI_API_VERSION
}

/// Allocate a new engine handle, or return null if initialization fails.
#[unsafe(no_mangle)]
pub extern "C" fn sumpair_ffi_new() -> *mut SumpairHandle {
    match catch_unwind(Engine::new) {
        Ok(Ok(engine)) => Box::into_raw(Box::new(SumpairHandle {
            engine: Mutex::new(engine),
        })),
        Ok(Err(_)) | Err(_) => std::ptr::null_mut(),
    }
}

/// Free an engine handle. Passing null is a no-op.
///
/// # Safety
/// `handle` must be null or a pointer returned by [`sumpair_ffi_new`] that has not been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sumpair_ffi_free(handle: *mut SumpairHandle) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(Box::from_raw(handle));
    }));
}

/// Handle one JSON request; returns a newly allocated JSON response string that must be freed
/// with [`sumpair_ffi_string_free`]. Never returns null except on impossible allocation failure.
///
/// # Safety
/// - `handle` must be a valid pointer from [`sumpair_ffi_new`] (or null, which yields an error
///   envelope) and must not be freed concurrently.
/// - `request_json` must be null or a pointer to a NUL-terminated string valid for the duration
///   of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sumpair_ffi_call(
    handle: *mut SumpairHandle,
    request_json: *const c_char,
) -> *mut c_char {
    let response = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return failure_response("null_handle", "engine handle is null");
        }
        if request_json.is_null() {
            return failure_response("invalid_argument", "request_json is null");
        }
        let request = match unsafe { CStr::from_ptr(request_json) }.to_str() {
            Ok(request) => request,
            Err(_) => return failure_response("invalid_utf8", "request JSON is not valid UTF-8"),
        };
        let handle_ref = unsafe { &*handle };
        match handle_ref.engine.lock() {
            Ok(mut engine) => engine.call_json(request),
            Err(_) => failure_response("internal_error", "engine lock is poisoned"),
        }
    }));
    let text = match response {
        Ok(text) => text,
        Err(_) => failure_response("internal_error", "engine panicked"),
    };
    into_c_string(&text)
}

/// Free a string returned by [`sumpair_ffi_call`]. Passing null is a no-op.
///
/// # Safety
/// `text` must be null or a pointer returned by [`sumpair_ffi_call`] that has not been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sumpair_ffi_string_free(text: *mut c_char) {
    if text.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(text));
    }));
}

fn into_c_string(text: &str) -> *mut c_char {
    match CString::new(text) {
        Ok(text) => text.into_raw(),
        Err(_) => CString::new(
            "{\"ok\":false,\"error\":{\"code\":\"internal_error\",\"message\":\"response contained NUL\"}}",
        )
        .expect("static error envelope has no interior NUL")
        .into_raw()
    }
}
