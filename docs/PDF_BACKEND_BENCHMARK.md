# PDF Backend Benchmark

> Status: Phase 0 benchmark complete (2026-12-23); decision recorded in D-026. Evaluates the
> core-owned extraction trait from D-018. Synthetic fixtures only — no real statements.

## 1. Candidates and setup

| Component | Pure-Rust backend | PDFium backend |
|---|---|---|
| Extraction | `pdf-extract 0.12.1` (`lopdf 0.42.0`) | `pdfium-render 0.9.8` + PDFium |
| Native artifact | statically linked Rust code | `pdfium.dll` 7,904,768 bytes (chromium/8218, `bblanchon/pdfium-binaries`) |
| WASM artifact | core extraction cdylib | `pdfium.wasm` 5,298,237 bytes + `pdfium.js` 256,088 bytes (8046d, `paulocoutinhox/pdfium-lib`) |

- Environment: Windows 11, AMD Ryzen 5 7535HS, Rust 1.100.1, release profile.
- Corpus (all synthetic):
  - `fixtures/hdfc_savings/sample.pdf` — 3,146 bytes, 7 transactions.
  - `fixtures/icici_savings/sample.pdf` — 2,873 bytes, 4 transactions.
  - generated HDFC-shaped 600-row table PDF — 46,406 bytes, for scaling extraction only
    (not an adapter fixture).
- Timing: in-process full-document text extraction per call, 3 warm-up calls, then release
  timing samples; PDFium bindings loaded once and a fresh document loaded per call, matching
  the pure-Rust path. The large PDF used 15 samples; fixtures used 10 samples. Median reported.
- Text quality: compare whitespace tokens and run the HDFC/ICICI adapters over both extracted
  texts with identical synthetic `ParseOptions`; compare serialized rows exactly.
- WASM size: `wasm32-unknown-unknown` release cdylib exporting only a function that calls
  `PdfExtractBackend` (LTO, `opt-level = "s"`, `panic = "abort"`, stripped), measured raw and
  gzip-optimal. This measures extraction-linked core code, not JS binding glue. PDFium sizes
  are the upstream package's WASM module and JS loader, also raw and gzip-optimal for the wasm.

## 2. Results

### Extraction speed (median per full document)

| PDF | Pure Rust | PDFium | Pure / PDFium |
|---|---:|---:|---:|
| HDFC fixture (3.1 KB) | 1.7 ms | 2.9 ms | 0.60x (pure faster) |
| ICICI fixture (2.9 KB) | 2.3 ms | 2.6 ms | 0.86x (pure faster) |
| Generated 600-row table (46.4 KB) | 50.9 ms | 40.4 ms | 1.26x (PDFium faster) |

### Text quality and adapter parity

| Fixture | Tokens (pure / PDFium) | Pure tokens present in PDFium | Adapter rows | Rows identical (all fields) |
|---|---:|---:|---|---|
| HDFC | 118 / 118 | 118 / 118 | 7 vs 7, 0 warnings | yes |
| ICICI | 92 / 92 | 92 / 92 | 4 vs 4, 0 warnings | yes |

The generated scaling PDF was not an adapter fixture; both backends produced no parsed rows,
so its comparison is speed/token counts only. No encrypted-password or OCR benchmark was run.

### WASM footprint

| Artifact | Raw bytes | Gzip-optimal | Relative to pure Rust (gzip) |
|---|---:|---:|---:|
| Pure-Rust extraction-linked core | 1,413,051 | 534,919 | 1.00x |
| PDFium WASM | 5,298,237 | 2,457,030 | 4.59x |
| PDFium JS loader | 256,088 | not measured | extra |

PDFium's WASM build is monolithic (it includes rendering/parsing even when only extraction is
called), and WASM shells must ship and initialize it as a separate Emscripten module. Pure-Rust
extraction compiles into the same core WASM artifact as the rest of Sumpair.

## 3. Decision (D-026)

Keep the pure-Rust `pdf-extract`/`lopdf` backend for Phase 0. It matched PDFium on every
committed fixture (identical parsed rows) and won on the WASM footprint by ~4.6x (plus no extra
JS loader), while avoiding a 7.9 MB native dynamic library and platform-specific packaging.
PDFium's ~1.26x extraction speed advantage on the 600-row table and broader standards coverage
are worth revisiting if real-world synthetic fixtures show extraction failures or a throughput
problem; the D-018 trait keeps that swap isolated to `core/src/extract.rs` and its callers.

Limitations: small fixture corpus, one machine, temporary benchmark harness, and no encrypted/
malformed PDF corpus. Re-run this benchmark with any candidate backend change and record the
fixture parity result before switching.
