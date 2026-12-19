//! Built-in source adapters (`docs/PARSERS.md`).

pub mod generic_csv;
pub mod hdfc_savings_pdf;
pub mod icici_savings_pdf;
mod pdf_common;

pub use generic_csv::GenericCsvAdapter;
pub use hdfc_savings_pdf::HdfcSavingsPdfAdapter;
pub use icici_savings_pdf::IciciSavingsPdfAdapter;
