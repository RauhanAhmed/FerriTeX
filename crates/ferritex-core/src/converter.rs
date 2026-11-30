//! Stage 2: AST conversion and in-memory PDF emission.
//!
//! The pipeline is:
//!
//! 1. `tylax` converts the pre-processed LaTeX body into Typst markup.
//! 2. [`crate::style`] prepends the academic stylesheet and title block.
//! 3. [`crate::world::FerriWorld`] serves the source, fonts, and assets.
//! 4. `typst` lays the document out and `typst-pdf` renders PDF bytes.

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

use typst::diag::Warned;
use typst::layout::PagedDocument;

use crate::error::{FerriError, Result};
use crate::preprocessor::{self, PreparedDocument};
use crate::style;
use crate::world::FerriWorld;

/// Options for a single compilation.
#[derive(Debug, Clone, Default)]
pub struct CompileOptions {
    /// Uniform page margin override, e.g. `"1in"`.
    pub margin: Option<String>,
    /// Base font size override, e.g. `"11pt"`.
    pub font_size: Option<String>,
}

/// The successful result of a compilation.
#[derive(Debug, Clone)]
pub struct CompileOutput {
    pub pdf: Vec<u8>,
    pub warnings: Vec<String>,
    /// The generated Typst source. Always produced; callers decide whether to
    /// expose it.
    pub typst_source: String,
    pub page_count: usize,
    pub compile_time_ms: f64,
}

/// Compile a LaTeX document to PDF bytes entirely in memory.
pub fn compile(
    latex: &str,
    assets: &HashMap<String, Vec<u8>>,
    options: &CompileOptions,
) -> Result<CompileOutput> {
    let started = Instant::now();
    let prepared = preprocessor::preprocess(
        latex,
        assets,
        options.margin.as_deref(),
        options.font_size.as_deref(),
    )?;
    let mut warnings = prepared.warnings.clone();

    let typed = convert_body(&prepared, &mut warnings)?;
    let typst_source = style::build_typst(&prepared, &typed);

    let (pdf, pages) = render(&typst_source, &prepared.assets, &mut warnings)?;

    Ok(CompileOutput {
        pdf,
        warnings,
        typst_source,
        page_count: pages,
        compile_time_ms: elapsed_ms(started),
    })
}

/// Compile many documents in parallel, preserving input order.
///
/// Every document is independent; parallelism comes from `rayon`. The first
/// failure (in input order) is reported with its document index attached.
pub fn compile_batch(
    documents: &[String],
    assets: &HashMap<String, Vec<u8>>,
    options: &CompileOptions,
) -> Result<Vec<CompileOutput>> {
    use rayon::prelude::*;

    let results: Vec<Result<CompileOutput>> = documents
        .par_iter()
        .map(|doc| compile(doc, assets, options))
        .collect();

    let mut outputs = Vec::with_capacity(results.len());
    for (index, result) in results.into_iter().enumerate() {
        match result {
            Ok(output) => outputs.push(output),
            Err(err) => {
                return Err(with_document_index(err, index));
            }
        }
    }
    Ok(outputs)
}

fn with_document_index(err: FerriError, index: usize) -> FerriError {
    match err {
        FerriError::Syntax {
            message,
            line,
            column,
            snippet,
        } => FerriError::Syntax {
            message: format!("document {index}: {message}"),
            line,
            column,
            snippet,
        },
        FerriError::Unsupported {
            message,
            feature,
            line,
            hint,
        } => FerriError::Unsupported {
            message: format!("document {index}: {message}"),
            feature,
            line,
            hint,
        },
        FerriError::AssetNotFound {
            message,
            asset_name,
        } => FerriError::AssetNotFound {
            message: format!("document {index}: {message}"),
            asset_name,
        },
        FerriError::Compilation {
            message,
            engine,
            details,
        } => FerriError::Compilation {
            message: format!("document {index}: {message}"),
            engine,
            details,
        },
    }
}

fn convert_body(prepared: &PreparedDocument, warnings: &mut Vec<String>) -> Result<String> {
    // A panic inside the converter must never escape into the caller.
    let converted = catch_unwind(AssertUnwindSafe(|| {
        tylax::core::latex2typst::LatexConverter::new()
            .convert_document_with_diagnostics(&prepared.body)
    }));

    match converted {
        Ok(result) => {
            for warning in result.warnings {
                warnings.push(warning.to_string());
            }
            let cleaned = postprocess_typst(&result.output);
            Ok(crate::preprocessor::apply_table_specs(
                &cleaned,
                &prepared.table_specs,
                prepared.table_inset.as_deref(),
            ))
        }
        Err(_) => Err(FerriError::compilation(
            "the LaTeX converter panicked",
            "this is a bug in the conversion layer; please report the input",
        )),
    }
}

/// Fix up conversion artefacts that Typst would otherwise reject.
fn postprocess_typst(typst: &str) -> String {
    let mut out = String::with_capacity(typst.len());
    for line in typst.lines() {
        let trimmed = line.trim_start();
        // Drop the converter's own preamble rules; FerriTeX supplies its own.
        if trimmed.starts_with("#set page(")
            || trimmed.starts_with("#set heading(numbering:")
            || trimmed.starts_with("#set math.equation(numbering:")
            || trimmed.starts_with("#set document(")
        {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }

    // Remove trailing converter warning comments so they cannot leak into the PDF.
    let mut cleaned = String::with_capacity(out.len());
    let mut in_warning_block = false;
    for line in out.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("// Conversion warnings:") {
            in_warning_block = true;
            continue;
        }
        if in_warning_block {
            if trimmed.starts_with("//") || trimmed.is_empty() {
                continue;
            }
            in_warning_block = false;
        }
        cleaned.push_str(line);
        cleaned.push('\n');
    }

    // `#text(size: ..)` inside a heading is fine, but an empty `[]` body from a
    // stripped command can trip Typst. Collapse runs of blank placeholder text.
    let cleaned = cleaned.replace("#[]", "");
    escape_stray_references(&cleaned)
}

/// `tylax` emits `@identifier` for `\ref`/`\cite`, but a bare `@` in prose (an
/// email address, a handle) also looks like a Typst reference and fails to
/// resolve. Escape those stray `@`s while leaving genuine references (and any
/// `@` inside a string literal, such as a `mailto:` destination) untouched.
fn escape_stray_references(typst: &str) -> String {
    // Collect every label defined in the document; these are the only targets a
    // reference may legitimately point at.
    let mut labels: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let bytes = typst.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric()
                    || bytes[j] == b'-'
                    || bytes[j] == b'_'
                    || bytes[j] == b':')
            {
                j += 1;
            }
            if bytes.get(j) == Some(&b'>') && j > i + 1 {
                labels.insert(&typst[i + 1..j]);
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }

    let mut out = String::with_capacity(typst.len());
    let mut i = 0usize;
    let mut in_string = false;
    let chars: Vec<char> = typst.chars().collect();
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                // Copy an escape sequence verbatim.
                out.push(c);
                if let Some(next) = chars.get(i + 1) {
                    out.push(*next);
                    i += 2;
                    continue;
                }
                i += 1;
            }
            '"' => {
                in_string = !in_string;
                out.push(c);
                i += 1;
            }
            '@' if !in_string => {
                // Read the following identifier.
                let mut j = i + 1;
                let mut ident = String::new();
                while j < chars.len()
                    && (chars[j].is_alphanumeric()
                        || chars[j] == '-'
                        || chars[j] == '_'
                        || chars[j] == ':')
                {
                    ident.push(chars[j]);
                    j += 1;
                }
                if !ident.is_empty() && labels.contains(ident.as_str()) {
                    out.push('@');
                    out.push_str(&ident);
                    i = j;
                } else if !ident.is_empty() {
                    // Stray `@`: escape it so Typst treats it as literal text.
                    out.push('\\');
                    out.push('@');
                    out.push_str(&ident);
                    i = j;
                } else {
                    out.push(c);
                    i += 1;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn render(
    typst_source: &str,
    assets: &HashMap<String, Vec<u8>>,
    warnings: &mut Vec<String>,
) -> Result<(Vec<u8>, usize)> {
    let world = FerriWorld::new(typst_source.to_string(), assets);

    let compiled = catch_unwind(AssertUnwindSafe(|| typst::compile::<PagedDocument>(&world)));
    let Warned {
        output,
        warnings: diags,
    } = match compiled {
        Ok(warned) => warned,
        Err(_) => {
            return Err(FerriError::compilation(
                "the layout engine panicked",
                "this is a bug in the typesetting layer; please report the input",
            ))
        }
    };

    for diagnostic in diags.iter() {
        warnings.push(diagnostic.message.to_string());
    }

    let document = match output {
        Ok(document) => document,
        Err(errors) => {
            let details = errors
                .iter()
                .map(|d| d.message.to_string())
                .collect::<Vec<_>>()
                .join("; ");
            return Err(FerriError::compilation(
                "the generated Typst could not be laid out",
                details,
            ));
        }
    };

    let pages = document.pages.len();
    let pdf_options = typst_pdf::PdfOptions::default();
    let pdf = typst_pdf::pdf(&document, &pdf_options).map_err(|errors| {
        let details = errors
            .iter()
            .map(|d| d.message.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        FerriError::compilation("PDF export failed", details)
    })?;

    Ok((pdf, pages))
}

fn elapsed_ms(started: Instant) -> f64 {
    let nanos = started.elapsed().as_nanos() as f64;
    (nanos / 1_000_000.0 * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(body: &str) -> String {
        format!("\\documentclass{{article}}\\begin{{document}}{body}\\end{{document}}")
    }

    fn compile_ok(latex: &str) -> CompileOutput {
        compile(latex, &HashMap::new(), &CompileOptions::default())
            .expect("compilation should succeed")
    }

    #[test]
    fn minimal_document_produces_pdf() {
        let out = compile_ok(&doc("Hello, world!"));
        assert!(out.pdf.starts_with(b"%PDF-1."));
        assert!(out.page_count >= 1);
        assert!(out.pdf.len() > 1000);
    }

    #[test]
    fn math_document_compiles() {
        let out = compile_ok(&doc(r"Inline $E = mc^2$ and display:
\begin{equation}
  \int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
\end{equation}"));
        assert!(out.pdf.starts_with(b"%PDF-1."));
    }

    #[test]
    fn table_compiles() {
        let out = compile_ok(&doc(r"\begin{tabular}{lcr}
\toprule
Name & Value & Unit \\
\midrule
Alpha & 1.0 & m \\
\bottomrule
\end{tabular}"));
        assert!(out.pdf.starts_with(b"%PDF-1."));
    }

    #[test]
    fn headings_and_lists_compile() {
        let out = compile_ok(&doc(r"\section{Introduction}
Body text.
\subsection{Sub}
\begin{itemize}\item One\item Two\end{itemize}
\begin{enumerate}\item First\item Second\end{enumerate}"));
        assert!(out.pdf.starts_with(b"%PDF-1."));
    }

    #[test]
    fn title_block_compiles() {
        let src = "\\documentclass{article}\\title{T}\\author{A}\\begin{document}\\maketitle Body\\end{document}";
        let out = compile_ok(src);
        assert!(out.pdf.starts_with(b"%PDF-1."));
        assert!(out.typst_source.contains('T'));
    }

    #[test]
    fn unicode_accents_compile() {
        let out = compile_ok(&doc("Café naïve — α β γ ∑ ∞"));
        assert!(out.pdf.starts_with(b"%PDF-1."));
    }

    #[test]
    fn determinism_same_input_same_bytes() {
        let src = doc("Deterministic output please.");
        let a = compile_ok(&src);
        let b = compile_ok(&src);
        assert_eq!(a.pdf, b.pdf);
    }

    #[test]
    fn missing_image_is_asset_error() {
        let src = doc("\\includegraphics{missing.png}");
        let err = compile(&src, &HashMap::new(), &CompileOptions::default()).unwrap_err();
        assert!(matches!(err, FerriError::AssetNotFound { .. }));
        assert_eq!(err.asset_name(), Some("missing.png"));
    }

    #[test]
    fn supplied_image_compiles() {
        // A 1x1 transparent PNG.
        let png: Vec<u8> = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let mut assets = HashMap::new();
        assets.insert("fig.png".to_string(), png);
        let src = doc("\\includegraphics[width=0.3\\linewidth]{fig.png}");
        let out = compile(&src, &assets, &CompileOptions::default()).unwrap();
        assert!(out.pdf.starts_with(b"%PDF-1."));
    }

    #[test]
    fn margin_and_font_overrides_apply() {
        let options = CompileOptions {
            margin: Some("2cm".into()),
            font_size: Some("12pt".into()),
        };
        let out = compile(&doc("Sized"), &HashMap::new(), &options).unwrap();
        assert!(out.typst_source.contains("2cm"));
        assert!(out.typst_source.contains("12pt"));
    }

    #[test]
    fn batch_preserves_order_and_indices_errors() {
        let docs = vec![doc("one"), doc("two"), doc("three")];
        let outputs = compile_batch(&docs, &HashMap::new(), &CompileOptions::default()).unwrap();
        assert_eq!(outputs.len(), 3);
        for output in &outputs {
            assert!(output.pdf.starts_with(b"%PDF-1."));
        }

        let bad = vec![doc("fine"), doc("\\frac{1}{2")];
        let err = compile_batch(&bad, &HashMap::new(), &CompileOptions::default()).unwrap_err();
        assert!(err.to_string().contains("document 1"));
    }
}
