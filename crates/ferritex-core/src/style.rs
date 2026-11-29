//! Classic LaTeX styling expressed as Typst `#set`/`#show` rules.
//!
//! The generated rules reproduce the look of a default Overleaf `article`
//! document: New Computer Modern typography, justified paragraphs, LaTeX's
//! first-line indent convention, numbered headings, and page numbers centred at
//! the foot of each page.

use crate::preprocessor::{Margins, PreparedDocument, Shim};

/// Build the full Typst document for a pre-processed LaTeX source.
pub fn build_typst(prepared: &PreparedDocument, converted_body: &str) -> String {
    let mut out = String::with_capacity(converted_body.len() + 2400);

    out.push_str(&page_rules(prepared));
    out.push_str(&text_rules(prepared));
    out.push_str(&heading_rules(prepared));
    out.push_str(&list_rules());
    out.push_str(&misc_rules(prepared));
    out.push('\n');

    // The title block spans the full text width even in two-column layouts,
    // matching how LaTeX floats `\maketitle` above the column area.
    if prepared.maketitle {
        if let Some(title_block) = title_block(prepared) {
            out.push_str(&title_block);
            out.push('\n');
        }
    }

    let body = prepared.expand_raw_blocks(converted_body);
    if prepared.two_column {
        // A `columns` block lets the title span both columns while the body
        // flows in two columns.
        out.push_str("#columns(2, gutter: 18pt)[\n");
        out.push_str(&body);
        out.push_str("\n]\n");
    } else {
        out.push_str(&body);
        out.push('\n');
    }
    out
}

fn page_rules(prepared: &PreparedDocument) -> String {
    let Margins {
        top,
        bottom,
        left,
        right,
    } = &prepared.margins;
    format!(
        "#set page(\n  paper: \"{}\",\n  margin: (top: {top}, bottom: {bottom}, left: {left}, right: {right}),\n  numbering: \"1\",\n  number-align: center,\n)\n",
        prepared.paper
    )
}

fn text_rules(prepared: &PreparedDocument) -> String {
    let size = prepared.font_size;
    let leading = (size * 1.2).round() / size; // 1.2 baseline stretch, LaTeX-like
    let _ = leading;
    format!(
        "#set text(\n  font: (\"New Computer Modern\", \"New Computer Modern Math\"),\n  size: {size}pt,\n  lang: \"en\",\n  region: \"us\",\n)\n\
         #set math.equation(block: true)\n\
         #set par(\n  justify: true,\n  leading: 0.65em,\n  spacing: 0.65em,\n  first-line-indent: (amount: 1.5em, all: false),\n)\n\
         #set block(spacing: 1.1em)\n\
         #set text(hyphenate: true)\n"
    )
}

fn heading_rules(prepared: &PreparedDocument) -> String {
    let scale = |factor: f64| -> String {
        let value = (prepared.font_size * factor * 100.0).round() / 100.0;
        format!("{value}pt")
    };
    // LaTeX article sizes: \Large(14.4) \large(12) \normalsize(10)
    format!(
        "#set heading(numbering: \"1.1.1\")\n\
         #show heading.where(level: 1): set text(size: {}, weight: \"bold\")\n\
         #show heading.where(level: 2): set text(size: {}, weight: \"bold\")\n\
         #show heading.where(level: 3): set text(size: {}, weight: \"bold\", style: \"italic\")\n\
         #show heading.where(level: 1): it => block(above: 1.6em, below: 0.9em, it)\n\
         #show heading.where(level: 2): it => block(above: 1.3em, below: 0.7em, it)\n\
         #show heading.where(level: 3): it => block(above: 1.1em, below: 0.6em, it)\n\
         #show heading: set par(first-line-indent: 0pt)\n",
        scale(1.44),
        scale(1.2),
        scale(1.0),
    )
}

fn list_rules() -> String {
    "#set list(indent: 1.6em, body-indent: 0.6em, spacing: 0.32em, marker: ([•], [--], [\\*]))\n\
     #set enum(indent: 1.6em, body-indent: 0.6em, spacing: 0.32em, numbering: \"1.\")\n"
        .to_string()
}

fn misc_rules(prepared: &PreparedDocument) -> String {
    let mut out = String::new();
    out.push_str(
        "#set quote(block: true)\n\
         #set figure(gap: 1em)\n\
         #show figure.caption: set text(size: 0.92em)\n\
         #show figure.caption: set par(first-line-indent: 0pt)\n\
         #show figure.caption: it => block(it)\n\
         #show raw.where(block: true): set par(first-line-indent: 0pt)\n\
         #set raw(tab-size: 4)\n\
         #show ref: it => {\n  let f = it.element\n  if f != none and f.func() == figure and f.kind == \"bib\" {\n    link(f.location(), text(fill: rgb(\"#0b57d0\"), \"[\" + f.caption.body + \"]\"))\n  } else {\n    it\n  }\n}\n",
    );
    if prepared.hyperref {
        out.push_str(
            "#show link: it => text(fill: rgb(\"#0b57d0\"), it)\n\
             #set link(underline: false)\n",
        );
    }
    match prepared.shim {
        Shim::JakeResume => {
            out.push_str(
                "#set par(justify: false, leading: 0.58em, spacing: 0.55em, first-line-indent: 0pt)\n\
                 #set text(size: 10.5pt)\n\
                 #set list(indent: 1.2em, body-indent: 0.45em, spacing: 0.18em)\n\
                 #show heading.where(level: 1): set text(size: 12pt, weight: \"bold\")\n\
                 #show heading.where(level: 1): it => block(above: 0.9em, below: 0.35em)[\n  #it\n  #line(length: 100%, stroke: 0.5pt)\n]\n\
                 #set heading(numbering: none)\n",
            );
        }
        Shim::Ieee => {
            out.push_str(
                "#set text(size: 10pt)\n\
                 #set par(justify: true, leading: 0.58em, spacing: 0.5em, first-line-indent: 1em)\n\
                 #show heading.where(level: 1): set text(size: 10pt)\n\
                 #show heading.where(level: 1): it => align(left, smallcaps(text(weight: \"regular\", it)))\n\
                 #set heading(numbering: \"I.A\")\n\
                 #set enum(numbering: \"1)\")\n",
            );
        }
        Shim::Classic => {}
    }
    out
}

fn title_block(prepared: &PreparedDocument) -> Option<String> {
    let title = prepared.title.as_deref().unwrap_or("").trim();
    let author = prepared.author.as_deref().unwrap_or("").trim();
    let date = prepared.date.as_deref().map(str::trim);

    if title.is_empty() && author.is_empty() {
        return None;
    }

    let mut out = String::new();
    // Titles must not hyphenate: LaTeX does not break words in `\title`.
    out.push_str("#align(center)[#set text(hyphenate: false)\n");
    if !title.is_empty() {
        let escaped = render_lines(title, 1.7, true);
        out.push_str(&format!("  {escaped}\n\n"));
    }
    if !author.is_empty() {
        let escaped = render_lines(author, 1.05, false);
        out.push_str(&format!("  {escaped}\n\n"));
    }
    match date {
        Some("") => {}
        Some("\\today") | None => {
            out.push_str("  #datetime.today().display(\"[month repr:long] [day], [year]\")\n");
        }
        Some(other) => {
            let escaped = escape_markup(other);
            out.push_str(&format!("  #text(size: 1.05em)[{escaped}]\n"));
        }
    }
    out.push_str("]\n#v(1.2em)\n");
    Some(out)
}

/// Render a multi-line metadata string as centred lines.
///
/// LaTeX authors separate title and affiliation lines with `\\`, which
/// `tylax` never sees because this block is generated after conversion. Blank
/// lines become small vertical gaps (used between IEEE author blocks); single
/// newlines become hard line breaks.
fn render_lines(text: &str, scale: f64, bold: bool) -> String {
    let normalised = text.replace("\\\\", "\n");
    let mut out = String::new();
    let mut first = true;
    let mut pending_blank = false;

    for raw_line in normalised.split('\n') {
        let line = raw_line.trim();
        if line.is_empty() {
            pending_blank = true;
            continue;
        }
        if !first {
            if pending_blank {
                out.push_str("#v(0.35em)\n  ");
            } else {
                out.push_str("#linebreak()\n  ");
            }
        }
        pending_blank = false;
        first = false;
        let escaped = escape_markup(line);
        let weight = if bold { ", weight: \"bold\"" } else { "" };
        out.push_str(&format!("#text(size: {scale}em{weight})[{escaped}]"));
    }
    out
}

/// Escape Typst markup metacharacters in plain metadata strings.
fn escape_markup(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for c in src.chars() {
        match c {
            '*' | '_' | '`' | '$' | '#' | '<' | '>' | '@' | '\\' | '[' | ']' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preprocessor::Margins;
    use std::collections::HashMap;

    fn prepared() -> PreparedDocument {
        PreparedDocument {
            body: String::new(),
            shim: Shim::Classic,
            paper: "a4".into(),
            font_size: 10.0,
            margins: Margins::default(),
            two_column: false,
            title: Some("My Title".into()),
            author: Some("Me".into()),
            date: Some("\\today".into()),
            maketitle: true,
            hyperref: false,
            warnings: vec![],
            raw_blocks: vec![],
            assets: HashMap::new(),
        }
    }

    #[test]
    fn emits_page_and_font_rules() {
        let typst = build_typst(&prepared(), "Hello");
        assert!(typst.contains("#set page("));
        assert!(typst.contains("paper: \"a4\""));
        assert!(typst.contains("New Computer Modern"));
        assert!(typst.contains("Hello"));
    }

    #[test]
    fn emits_title_block_when_requested() {
        let typst = build_typst(&prepared(), "Body");
        assert!(typst.contains("My Title"));
        assert!(typst.contains("datetime.today"));
    }

    #[test]
    fn two_column_sets_columns() {
        let mut p = prepared();
        p.two_column = true;
        let typst = build_typst(&p, "");
        assert!(typst.contains("#columns(2,"));
    }

    #[test]
    fn escapes_metadata_markup() {
        assert_eq!(escape_markup("a*b_c"), "a\\*b\\_c");
    }
}
