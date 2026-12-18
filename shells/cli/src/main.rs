use std::process::ExitCode;

const HELP: &str = "\
sumpair - local-first statement reconciliation

Usage:
  sumpair --version    Print CLI, engine, and schema versions
  sumpair --help       Show this help

Phase 0 scaffold: the reconcile pipeline is not wired into the CLI yet.
";

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        None | Some("--help") | Some("-h") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("--version") | Some("-V") => {
            println!(
                "sumpair {} (core {}, schema {})",
                env!("CARGO_PKG_VERSION"),
                sumpair_core::ENGINE_VERSION,
                sumpair_core::SCHEMA_VERSION
            );
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown argument: {other}");
            eprintln!("run `sumpair --help` for usage");
            ExitCode::from(2)
        }
    }
}
