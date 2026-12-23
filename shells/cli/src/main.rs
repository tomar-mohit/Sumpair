use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sumpair_core::account::AccountKeyDeriver;
use sumpair_core::adapter::FileFormat;
use sumpair_core::export::{ExportOptions, ProvenanceLevel};
use sumpair_core::filter::DateWindow;
use sumpair_core::pipeline::{PipelineInput, PipelineOptions, run_pipeline};
use sumpair_core::reconcile::ReconcileConfig;

const HELP: &str = "\
sumpair - local-first statement reconciliation

Usage:
  sumpair [OPTIONS] <FILE>...
  sumpair --version
  sumpair --help

Reads PDF or CSV statements, reconciles them in memory, and writes surviving ledger rows to
stdout (or --output). No network calls.

Options:
  --from <YYYY-MM-DD>        Inclusive start of the ledger date window
  --to <YYYY-MM-DD>          Inclusive end of the ledger date window
  --format <json|csv>        Export format (default: json)
  --provenance <full|ids>    JSON provenance level (default: full; CSV is lossy)
  --output <PATH>            Write the export to PATH instead of stdout
  --account-label <LABEL>    Non-sensitive account label (default: \"Imported account\")
  --session-id <ID>          Session id recorded on rows (default: \"session-cli\")
  --own-name <NAME>          User-configured own-name fragment for transfer detection; repeatable
  --version, -V              Print CLI, engine, and schema versions
  --help, -h                 Show this help

Supported inputs: .pdf and .csv (detected by extension). Encrypted PDFs are not supported by
the CLI yet. Raw filenames never appear in rows, evidence, or exports.
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Json,
    Csv,
}

struct CliArgs {
    date_window: Option<DateWindow>,
    format: OutputFormat,
    provenance: ProvenanceLevel,
    output: Option<PathBuf>,
    account_label: String,
    session_id: String,
    own_names: Vec<String>,
    files: Vec<PathBuf>,
}

enum Action {
    Help,
    Version,
    Run(CliArgs),
}

enum CliError {
    Usage(String),
    Runtime(String),
}

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(message)) => {
            eprintln!("error: {message}");
            eprintln!("run `sumpair --help` for usage");
            ExitCode::from(2)
        }
        Err(CliError::Runtime(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn run(args: impl Iterator<Item = OsString>) -> Result<(), CliError> {
    let action = parse_args(args)?;
    let args = match action {
        Action::Help => {
            print!("{HELP}");
            return Ok(());
        }
        Action::Version => {
            println!(
                "sumpair {} (core {}, schema {})",
                env!("CARGO_PKG_VERSION"),
                sumpair_core::ENGINE_VERSION,
                sumpair_core::SCHEMA_VERSION
            );
            return Ok(());
        }
        Action::Run(args) => args,
    };

    let mut loaded = Vec::with_capacity(args.files.len());
    for (index, path) in args.files.iter().enumerate() {
        let format = file_format(path).ok_or_else(|| {
            CliError::Usage(format!(
                "input {} has an unsupported file extension; use .pdf or .csv",
                index + 1
            ))
        })?;
        let bytes = std::fs::read(path).map_err(|error| {
            CliError::Runtime(format!(
                "input {}: cannot read file ({:?})",
                index + 1,
                error.kind()
            ))
        })?;
        loaded.push((format, bytes));
    }
    let inputs: Vec<PipelineInput<'_>> = loaded
        .iter()
        .map(|(format, bytes)| PipelineInput {
            format: *format,
            bytes: bytes.as_slice(),
            password: None,
            source_file_label: None,
            account_label: args.account_label.clone(),
        })
        .collect();

    let salt = AccountKeyDeriver::generate_salt().map_err(|error| {
        CliError::Runtime(format!("cannot initialize account identity: {error}"))
    })?;
    let options = PipelineOptions {
        session_id: args.session_id.clone(),
        account_keys: AccountKeyDeriver::new(salt),
        reconcile: ReconcileConfig {
            own_names: args.own_names.clone(),
            date_window: args.date_window.clone(),
            ..ReconcileConfig::default()
        },
    };
    let output =
        run_pipeline(&inputs, &options).map_err(|error| CliError::Runtime(error.to_string()))?;
    for warning in &output.warnings {
        eprintln!("warning: {warning}");
    }

    let export_options = ExportOptions {
        provenance: args.provenance,
        ..ExportOptions::default()
    };
    let mut rendered = match args.format {
        OutputFormat::Json => output.export_json_with(&export_options),
        OutputFormat::Csv => output.export_csv_with(&export_options),
    }
    .map_err(|error| CliError::Runtime(error.to_string()))?;
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }

    match &args.output {
        Some(path) => std::fs::write(path, rendered.as_bytes()).map_err(|error| {
            CliError::Runtime(format!("cannot write output file ({:?})", error.kind()))
        })?,
        None => {
            let mut stdout = io::stdout().lock();
            stdout
                .write_all(rendered.as_bytes())
                .and_then(|_| stdout.flush())
                .map_err(|error| {
                    CliError::Runtime(format!("cannot write standard output ({:?})", error.kind()))
                })?;
        }
    }
    Ok(())
}

fn parse_args(mut args: impl Iterator<Item = OsString>) -> Result<Action, CliError> {
    let Some(first) = args.next() else {
        return Ok(Action::Help);
    };
    let mut all_args = std::iter::once(first).chain(args);
    let mut parsed = CliArgs {
        date_window: None,
        format: OutputFormat::Json,
        provenance: ProvenanceLevel::Full,
        output: None,
        account_label: "Imported account".into(),
        session_id: "session-cli".into(),
        own_names: Vec::new(),
        files: Vec::new(),
    };
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut options_ended = false;

    while let Some(raw) = all_args.next() {
        if !options_ended {
            if raw == "--" {
                options_ended = true;
                continue;
            }
            if let Some(text) = raw.to_str() {
                if text.starts_with('-') && text != "-" {
                    match text {
                        "--help" | "-h" => return Ok(Action::Help),
                        "--version" | "-V" => return Ok(Action::Version),
                        "--from" => from = Some(next_utf8(&mut all_args, "--from")?),
                        "--to" => to = Some(next_utf8(&mut all_args, "--to")?),
                        "--format" => {
                            parsed.format = match next_utf8(&mut all_args, "--format")?.as_str() {
                                "json" => OutputFormat::Json,
                                "csv" => OutputFormat::Csv,
                                _ => {
                                    return Err(CliError::Usage(
                                        "--format expects `json` or `csv`".into(),
                                    ));
                                }
                            };
                        }
                        "--provenance" => {
                            parsed.provenance =
                                match next_utf8(&mut all_args, "--provenance")?.as_str() {
                                    "full" => ProvenanceLevel::Full,
                                    "ids" => ProvenanceLevel::Ids,
                                    _ => {
                                        return Err(CliError::Usage(
                                            "--provenance expects `full` or `ids`".into(),
                                        ));
                                    }
                                };
                        }
                        "--output" => {
                            let value = next_os(&mut all_args, "--output")?;
                            if value.is_empty() {
                                return Err(CliError::Usage("--output requires a path".into()));
                            }
                            parsed.output = (value != "-").then(|| PathBuf::from(value));
                        }
                        "--account-label" => {
                            parsed.account_label = non_empty(
                                next_utf8(&mut all_args, "--account-label")?,
                                "--account-label",
                            )?;
                        }
                        "--session-id" => {
                            parsed.session_id = non_empty(
                                next_utf8(&mut all_args, "--session-id")?,
                                "--session-id",
                            )?;
                        }
                        "--own-name" => {
                            parsed.own_names.push(non_empty(
                                next_utf8(&mut all_args, "--own-name")?,
                                "--own-name",
                            )?);
                        }
                        other => {
                            return Err(CliError::Usage(format!("unknown option: {other}")));
                        }
                    }
                    continue;
                }
            }
        }
        parsed.files.push(PathBuf::from(raw));
    }

    if parsed.files.is_empty() {
        return Err(CliError::Usage("no input files provided".into()));
    }
    if from.is_some() || to.is_some() {
        parsed.date_window =
            Some(DateWindow::new(from, to).map_err(|error| CliError::Usage(error.to_string()))?);
    }
    Ok(Action::Run(parsed))
}

fn next_os(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<OsString, CliError> {
    args.next()
        .ok_or_else(|| CliError::Usage(format!("{flag} requires a value")))
}

fn next_utf8(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<String, CliError> {
    next_os(args, flag)?
        .into_string()
        .map_err(|_| CliError::Usage(format!("{flag} value must be valid UTF-8")))
}

fn non_empty(value: String, flag: &str) -> Result<String, CliError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(CliError::Usage(format!("{flag} must not be empty")));
    }
    Ok(trimmed.to_string())
}

fn file_format(path: &Path) -> Option<FileFormat> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "pdf" => Some(FileFormat::Pdf),
        "csv" => Some(FileFormat::Csv),
        "xlsx" => Some(FileFormat::Xlsx),
        _ => None,
    }
}
