//! Core-owned PDF text extraction behind a trait (D-018).
//!
//! Shells pass file bytes plus an optional transient password and receive text; the password
//! is never stored or logged (D-007). OCR of scanned/image-only PDFs is unsupported.

use pdf_extract::encryption::DecryptionError;
use pdf_extract::{Document, Error, OutputError, PlainTextOutput, output_doc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfExtractError {
    PasswordRequired,
    InvalidPassword,
    ScannedOrEmpty,
    Malformed(String),
}

impl std::fmt::Display for PdfExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PasswordRequired => f.write_str("PDF is encrypted; a password is required"),
            Self::InvalidPassword => f.write_str("PDF password is incorrect"),
            Self::ScannedOrEmpty => {
                f.write_str("PDF has no extractable text (scanned/image-only PDF unsupported)")
            }
            Self::Malformed(message) => write!(f, "cannot read PDF: {message}"),
        }
    }
}

impl std::error::Error for PdfExtractError {}

/// Extract printable text from PDF bytes with an optional transient password.
pub trait PdfTextExtractor {
    fn extract_text(&self, bytes: &[u8], password: Option<&str>)
    -> Result<String, PdfExtractError>;
}

/// Pure-Rust backend (`pdf-extract`/`lopdf`) behind [`PdfTextExtractor`].
#[derive(Debug, Default, Clone, Copy)]
pub struct PdfExtractBackend;

impl PdfExtractBackend {
    pub const NAME: &'static str = "pdf-extract";
    pub const VERSION: &'static str = "0.12.1";
}

impl PdfTextExtractor for PdfExtractBackend {
    fn extract_text(
        &self,
        bytes: &[u8],
        password: Option<&str>,
    ) -> Result<String, PdfExtractError> {
        let mut document = Document::load_mem(bytes).map_err(map_lopdf_error)?;
        if document.is_encrypted() {
            let password = password.ok_or(PdfExtractError::PasswordRequired)?;
            document.decrypt(password).map_err(map_lopdf_error)?;
        }
        let mut text = String::new();
        {
            let mut output = PlainTextOutput::new(&mut text);
            output_doc(&document, &mut output).map_err(map_output_error)?;
        }
        if text.trim().is_empty() {
            return Err(PdfExtractError::ScannedOrEmpty);
        }
        Ok(text)
    }
}

fn map_lopdf_error(error: Error) -> PdfExtractError {
    match error {
        Error::Decryption(DecryptionError::IncorrectPassword) => PdfExtractError::InvalidPassword,
        other => PdfExtractError::Malformed(other.to_string()),
    }
}

fn map_output_error(error: OutputError) -> PdfExtractError {
    match error {
        OutputError::PdfError(inner) => map_lopdf_error(inner),
        other => PdfExtractError::Malformed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_pdf_bytes() {
        let result = PdfExtractBackend.extract_text(b"not a pdf", None);
        assert!(matches!(result, Err(PdfExtractError::Malformed(_))));
    }
}
