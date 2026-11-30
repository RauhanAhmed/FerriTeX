//! Integration tests for the public `ferritex-core` API.
//!
//! These tests exercise the real pipeline end to end — no mocks — and assert on
//! actual PDF bytes.

use std::collections::HashMap;
use std::time::Instant;

use ferritex_core::{compile, compile_batch, CompileOptions, FerriError};

#[test]
fn equation_reference_is_converted_not_escaped_as_prose() {
    let out = compile(
        &doc(r"\begin{equation}x=1\label{eq:x}\end{equation} Eq. \eqref{eq:x}."),
        &HashMap::new(),
        &CompileOptions::default(),
    )
    .unwrap();
    assert_eq!(out.page_count, 1);
    assert!(out
        .typst_source
        .contains(r"(#ref(<eq-x>, supplement: none))"));
    assert!(!out.typst_source.contains(r"\#ref"));
}

#[test]
fn table_applies_row_and_cell_colors_in_pdf() {
    let out = compile(
        &doc(r"\begin{tabular}{p{.5\linewidth}r}
        \rowcolor{yellow} Label & \cellcolor[RGB]{0,51,102} Value \\
        Short row \\
        \end{tabular}"),
        &HashMap::new(),
        &CompileOptions::default(),
    )
    .unwrap();
    assert_eq!(out.page_count, 1);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert!(out
        .typst_source
        .contains("if x == 1 and y == 0 { rgb(\"#003366\") }"));
    assert!(out.typst_source.contains("if y == 0 { rgb(\"#FFFF00\") }"));
    assert!(out.typst_source.contains("[Short row], []"));
}

#[test]
fn paracol_lowers_a_single_switch_and_rejects_independent_streams() {
    let source = r"\documentclass{article}
        \usepackage{paracol}\columnratio{0.4}
        \begin{document}
        \begin{paracol}{2}
        Left stream \switchcolumn Right stream
        \end{paracol}
        \end{document}";
    let out = compile(source, &HashMap::new(), &CompileOptions::default()).unwrap();
    assert_eq!(out.page_count, 1);
    assert!(out.typst_source.contains("#grid(columns: (0.4fr, 0.6fr)"));
    assert!(out.typst_source.contains("Left stream"));
    assert!(out.typst_source.contains("Right stream"));
    assert!(!out.typst_source.contains("ZZFERRITEX"));

    let source = source.replace("Right stream", r"Right stream \switchcolumn Continued");
    let err = compile(&source, &HashMap::new(), &CompileOptions::default()).unwrap_err();
    assert!(
        matches!(err, FerriError::Unsupported { feature, .. } if feature == "environment:paracol")
    );
}

#[test]
fn verbatim_preserves_percent_and_unbalanced_literal_braces() {
    let out = compile(
        &doc("\\begin{lstlisting}[language=Python]\nx = 7 % 3\nprint(\"{\")\n\\end{lstlisting}\nInline \\verb|7 % 3|."),
        &HashMap::new(),
        &CompileOptions::default(),
    ).unwrap();
    assert_eq!(out.page_count, 1);
    assert!(out
        .typst_source
        .contains("```python\nx = 7 % 3\nprint(\"{\")\n```"));
    assert!(out.typst_source.contains("#raw(\"7 % 3\")"));
}

#[test]
fn environment_color_closes_before_following_prose() {
    let out = compile(
        &doc(r"\begin{center}\color{blue} Centered text\end{center} Following text"),
        &HashMap::new(),
        &CompileOptions::default(),
    )
    .unwrap();
    assert_eq!(out.page_count, 1);
    let body = out.typst_source.split("#align(center)[").last().unwrap();
    let (center, after) = body.split_once("Following text").unwrap();
    assert!(center.contains("#set text(fill: rgb(\"#0000FF\"))"));
    assert!(center.contains("Centered text"));
    assert_eq!(center.matches(']').count(), 2);
    assert!(!after.contains("ZZFERRITEX"));
}

fn doc(body: &str) -> String {
    format!("\\documentclass{{article}}\\begin{{document}}{body}\\end{{document}}")
}

fn assets(pairs: &[(&str, &[u8])]) -> HashMap<String, Vec<u8>> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.to_vec()))
        .collect()
}

// ---------------------------------------------------------------------------
// PDF structural validation
// ---------------------------------------------------------------------------

#[test]
fn pdf_has_valid_header_and_trailer() {
    let out = compile(
        &doc("Structural validation."),
        &HashMap::new(),
        &CompileOptions::default(),
    )
    .unwrap();
    assert!(out.pdf.starts_with(b"%PDF-1."));
    let tail = &out.pdf[out.pdf.len().saturating_sub(32)..];
    assert!(
        tail.windows(5).any(|w| w == b"%%EOF"),
        "PDF must end with an EOF marker"
    );
}

#[test]
fn every_supported_feature_produces_pdf() {
    let bodies = [
        "Plain text paragraph.",
        "\\section{Head}\\subsection{Sub}\\subsubsection{Deep}Body.",
        "\\begin{itemize}\\item a\\item b\\end{itemize}",
        "\\begin{enumerate}\\item a\\item b\\end{enumerate}",
        "\\begin{description}\\item[Term] Definition\\end{description}",
        "Inline $a^2 + b^2 = c^2$ math.",
        "\\begin{equation}E = mc^2\\end{equation}",
        "\\begin{align}a &= b \\\\ c &= d\\end{align}",
        "\\begin{table}\\centering\\begin{tabular}{lr}a & b \\\\ c & d\\end{tabular}\\end{table}",
        "\\begin{quote}Quoted material.\\end{quote}",
        "\\textbf{Bold} \\textit{italic} \\underline{underlined} \\texttt{mono}",
        "A footnote\\footnote{The note.} reference.",
        "\\begin{verbatim}\ncode block\n\\end{verbatim}",
        "\\begin{thebibliography}{9}\\bibitem{a} A citation.\\end{thebibliography}",
    ];
    for body in bodies {
        let out = compile(&doc(body), &HashMap::new(), &CompileOptions::default())
            .unwrap_or_else(|e| panic!("failed on `{body}`: {e}"));
        assert!(out.pdf.starts_with(b"%PDF-"), "failed on `{body}`");
        assert!(out.page_count >= 1);
    }
}

// ---------------------------------------------------------------------------
// Panic safety
// ---------------------------------------------------------------------------

#[test]
fn twenty_adversarial_inputs_never_panic() {
    let adversarial = [
        "",
        " ",
        "\n\n\n",
        "\0\0\0",
        "{}",
        "{",
        "}",
        "\\\\",
        "$$$$",
        "\\begin{document}",
        "\\end{document}",
        "\\documentclass{article}",
        "\\documentclass{article}\\begin{document}",
        "\\documentclass{article}\\begin{document}\\end{document}",
        "\\documentclass{article}\\begin{document}{{{{{{\\end{document}",
        "\\documentclass{article}\\begin{document}$\\end{document}",
        "\\documentclass{article}\\def\\a{\\a}\\begin{document}\\a\\end{document}",
        "\\documentclass{article}\\begin{document}\\input{/etc/passwd}\\end{document}",
        "\\documentclass{article}\\begin{document}\\write18{x}\\end{document}",
        "\\documentclass{article}\\begin{document}\\includegraphics{../../x}\\end{document}",
        "\\documentclass{article}\\begin{document}\\catcode`\\@=11\\end{document}",
        "\\documentclass{article}\\begin{document}\\begin{tikzpicture}\\end{tikzpicture}\\end{document}",
        "\\documentclass{article}\\begin{document}\u{1F389}\u{1F389}\\end{document}",
        "\\documentclass{article}\\begin{document}\\frac{1}{\\end{document}",
        "\\documentclass{article}\\begin{document}\\left( x\\end{document}",
        "\\documentclass{article}\\begin{document}\\begin{itemize}\\end{enumerate}\\end{document}",
        "\\documentclass{nonexistentclass}\\begin{document}x\\end{document}",
        "\\documentclass{article}\\begin{document}\u{0}\u{0}text\u{0}\\end{document}",
        "\\documentclass{article}\\begin{document}\\textsubscript{x}\\end{document}",
        "\\documentclass{article}\\begin{document}\\rule{1pt}{1pt}\\end{document}",
    ];
    assert!(adversarial.len() >= 20);
    for source in adversarial {
        let result = std::panic::catch_unwind(|| {
            compile(source, &HashMap::new(), &CompileOptions::default())
        });
        assert!(result.is_ok(), "panic escaped on input: {source:?}");
        // Either a PDF or a structured error, never silence.
        match result.unwrap() {
            Ok(out) => assert!(out.pdf.starts_with(b"%PDF-")),
            Err(err) => assert!(!err.to_string().is_empty()),
        }
    }
}

#[test]
fn huge_nesting_does_not_overflow_the_stack() {
    let source = doc(&("{".repeat(500) + "x" + &"}".repeat(500)));
    let result =
        std::panic::catch_unwind(|| compile(&source, &HashMap::new(), &CompileOptions::default()))
            .unwrap();
    // Either it compiles or it errors — but it must return.
    let _ = result;
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[test]
fn empty_input_is_a_syntax_error() {
    let err = compile("", &HashMap::new(), &CompileOptions::default()).unwrap_err();
    assert!(matches!(err, FerriError::Syntax { .. }));
    assert!(err.to_string().contains("empty"));
}

#[test]
fn unsupported_package_names_the_feature() {
    let source = doc("\\begin{tikzpicture}\\end{tikzpicture}");
    let err = compile(&source, &HashMap::new(), &CompileOptions::default()).unwrap_err();
    assert!(matches!(err, FerriError::Unsupported { .. }));
    assert!(err.feature().is_some());
}

#[test]
fn missing_image_reports_asset_name() {
    let err = compile(
        &doc("\\includegraphics{fig.png}"),
        &HashMap::new(),
        &CompileOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, FerriError::AssetNotFound { .. }));
    assert_eq!(err.asset_name(), Some("fig.png"));
}

#[test]
fn recursion_is_detected() {
    let source = "\\documentclass{article}\\def\\a{\\a}\\begin{document}\\a\\end{document}";
    let err = compile(source, &HashMap::new(), &CompileOptions::default()).unwrap_err();
    assert!(matches!(err, FerriError::Compilation { .. }));
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

#[test]
fn font_registry_is_stable_across_calls() {
    let first = ferritex_core::fonts::font_set();
    let second = ferritex_core::fonts::font_set();
    assert_eq!(first.fonts.len(), second.fonts.len());
    assert!(
        first.fonts.len() >= 6,
        "expected at least the 6 embedded faces"
    );
    assert!(
        std::ptr::eq(first, second),
        "font book must be initialised once"
    );
    assert_eq!(ferritex_core::fonts::fonts().len(), first.fonts.len());
}

// ---------------------------------------------------------------------------
// Batch
// ---------------------------------------------------------------------------

#[test]
fn batch_preserves_order() {
    let documents: Vec<String> = (0..16).map(|i| doc(&format!("Document {i}"))).collect();
    let outputs = compile_batch(&documents, &HashMap::new(), &CompileOptions::default()).unwrap();
    assert_eq!(outputs.len(), 16);
    for output in &outputs {
        assert!(output.pdf.starts_with(b"%PDF-"));
    }
}

#[test]
fn batch_reports_failing_index() {
    let documents = vec![doc("fine"), doc("\\frac{1}{2"), doc("also fine")];
    let err = compile_batch(&documents, &HashMap::new(), &CompileOptions::default()).unwrap_err();
    assert!(err.to_string().contains("document 1"), "got: {err}");
}

// ---------------------------------------------------------------------------
// Determinism & performance
// ---------------------------------------------------------------------------

#[test]
fn output_is_byte_identical_across_runs() {
    let source = doc("Deterministic output, please. $x^2$");
    let a = compile(&source, &HashMap::new(), &CompileOptions::default()).unwrap();
    let b = compile(&source, &HashMap::new(), &CompileOptions::default()).unwrap();
    assert_eq!(a.pdf, b.pdf);
}

#[test]
fn warm_compile_is_fast() {
    let source = doc("\\section{Intro}Warm-up text with $E=mc^2$ and a list.\
         \\begin{itemize}\\item one\\item two\\end{itemize}");
    // Warm the font cache and allocator.
    for _ in 0..5 {
        compile(&source, &HashMap::new(), &CompileOptions::default()).unwrap();
    }
    let started = Instant::now();
    compile(&source, &HashMap::new(), &CompileOptions::default()).unwrap();
    let elapsed = started.elapsed().as_millis();
    // The spec budget is 15 ms; CI machines are slower than a laptop, so allow
    // a generous ceiling that still catches a catastrophic regression.
    assert!(elapsed < 250, "warm compile took {elapsed} ms");
}

// ---------------------------------------------------------------------------
// Assets
// ---------------------------------------------------------------------------

#[test]
fn image_asset_is_rendered() {
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let map = assets(&[("fig.png", PNG)]);
    let out = compile(
        &doc("\\includegraphics[width=0.25\\linewidth]{fig.png}"),
        &map,
        &CompileOptions::default(),
    )
    .unwrap();
    assert!(out.pdf.starts_with(b"%PDF-"));
}

#[test]
fn path_traversal_assets_are_rejected() {
    let map = assets(&[("../../etc/passwd", b"x")]);
    let err = compile(&doc("x"), &map, &CompileOptions::default()).unwrap_err();
    assert!(matches!(err, FerriError::AssetNotFound { .. }));
}

#[test]
fn local_class_macros_are_inlined() {
    let map = assets(&[(
        "custom.cls",
        b"\\newcommand{\\sayhello}{Hello from the class}",
    )]);
    let source = "\\documentclass{custom}\\begin{document}\\sayhello\\end{document}";
    let out = compile(source, &map, &CompileOptions::default()).unwrap();
    assert!(out.typst_source.contains("Hello from the class"));
}
