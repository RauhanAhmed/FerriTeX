//! Classic LaTeX styling expressed as Typst `#set`/`#show` rules.
//!
//! The generated rules reproduce the look of a default Overleaf `article`
//! document: New Computer Modern typography, justified paragraphs, LaTeX's
//! first-line indent convention, numbered headings, and page numbers centred at
//! the foot of each page. Explicit `titlesec`, `fancyhdr`, `setspace`, and
//! `enumitem` declarations replace the defaults rather than being layered on
//! top of them.

use crate::preprocessor::{FontFamily, ListStyle, Margins, PreparedDocument, Shim};

/// Build the full Typst document for a pre-processed LaTeX source.
pub fn build_typst(prepared: &PreparedDocument, converted_body: &str) -> String {
    let mut out = String::with_capacity(converted_body.len() + 3200);

    out.push_str(&page_rules(prepared));
    out.push_str(&text_rules(prepared));
    for (name, color) in &prepared.colors {
        out.push_str(&format!("#let ferritex-color-{name} = {color}\n"));
    }
    out.push_str(&heading_rules(prepared));
    out.push_str(&list_rules(prepared));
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

    let has_chrome = prepared.page_header.is_some() || prepared.page_footer.is_some();
    let numbering = match prepared.page_numbering.as_deref() {
        Some("none") => "none".to_string(),
        Some(pattern) => format!("\"{pattern}\""),
        None if has_chrome => "none".to_string(),
        None => "\"1\"".to_string(),
    };

    let mut out = format!(
        "#set page(\n  paper: \"{}\",\n  margin: (top: {top}, bottom: {bottom}, left: {left}, right: {right}),\n  numbering: {numbering},\n  number-align: center,\n",
        prepared.paper
    );

    if let Some(header) = &prepared.page_header {
        let mut content = header.clone();
        if let Some(rule) = &prepared.headrule {
            content.push_str(&format!("\n#line(length: 100%, stroke: {rule})"));
        }
        out.push_str(&format!("  header: [{content}],\n  header-ascent: 1em,\n"));
    } else if let Some(rule) = &prepared.headrule {
        out.push_str(&format!(
            "  header: [#line(length: 100%, stroke: {rule})],\n  header-ascent: 1em,\n"
        ));
    }

    if let Some(footer) = &prepared.page_footer {
        out.push_str(&format!("  footer: [{footer}],\n  footer-descent: 1em,\n"));
    } else if has_chrome && prepared.page_numbering.as_deref() != Some("none") {
        out.push_str(
            "  footer: [#align(center)[#context counter(page).display()]],\n  footer-descent: 1em,\n",
        );
    }
    out.push_str(")\n");
    out
}

fn text_rules(prepared: &PreparedDocument) -> String {
    let size = prepared.font_size;
    let font = match prepared.font_family {
        FontFamily::Serif => "(\"New Computer Modern\", \"New Computer Modern Math\")",
        FontFamily::Sans => "(\"Inter\", \"New Computer Modern\")",
    };
    let leading = prepared
        .par
        .leading
        .clone()
        .unwrap_or_else(|| "0.65em".into());
    let spacing = prepared
        .par
        .spacing
        .clone()
        .unwrap_or_else(|| "0.65em".into());
    let indent = prepared
        .par
        .indent
        .clone()
        .unwrap_or_else(|| "1.5em".into());
    format!(
        "#set text(\n  font: {font},\n  size: {size}pt,\n  lang: \"en\",\n  region: \"us\",\n)\n\
         #set math.equation(block: true, numbering: \"(1)\")\n\
         #set par(\n  justify: true,\n  leading: {leading},\n  spacing: {spacing},\n  first-line-indent: (amount: {indent}, all: false),\n)\n\
         #set block(spacing: 1.1em)\n\
         #set text(hyphenate: true)\n"
    )
}

fn heading_rules(prepared: &PreparedDocument) -> String {
    let mut out = String::new();
    out.push_str("#set heading(numbering: \"1.1.1\")\n");

    // Defaults first, so class shims and explicit `titlesec` declarations that
    // follow win the cascade (later show rules take precedence in Typst).
    let defaults = [
        (1.44, true, false, 1.6, 0.9),
        (1.2, true, false, 1.3, 0.7),
        (1.0, true, true, 1.1, 0.6),
    ];
    for (index, (scale, bold, italic, above, below)) in defaults.iter().enumerate() {
        let level = index + 1;
        let size = scale_size(prepared.font_size * scale);
        let weight = if *bold { "bold" } else { "regular" };
        let style = if *italic { ", style: \"italic\"" } else { "" };
        out.push_str(&format!(
            "#show heading.where(level: {level}): set text(size: {size}pt, weight: \"{weight}\"{style})\n"
        ));
        out.push_str(&format!(
            "#show heading.where(level: {level}): it => block(above: {above}em, below: {below}em, it)\n"
        ));
    }

    // Class shims provide the template defaults.
    match prepared.shim {
        Shim::JakeResume => {
            out.push_str(
                "#set heading(numbering: none)\n\
                 #show heading.where(level: 1): set text(size: 12pt, weight: \"bold\")\n\
                 #show heading.where(level: 1): it => block(above: 0.9em, below: 0.35em)[\n  #it\n  #line(length: 100%, stroke: 0.5pt)\n]\n",
            );
        }
        Shim::Ieee => {
            out.push_str(
                "#set heading(numbering: \"I.A\")\n\
                 #show heading.where(level: 1): set text(size: 10pt, weight: \"regular\")\n\
                 #show heading.where(level: 1): it => align(left, smallcaps(text(weight: \"regular\", it)))\n",
            );
        }
        Shim::Classic => {}
    }

    // Explicit `titlesec` declarations sit on top of everything.
    for (index, (scale, _, _, above, below)) in defaults.iter().enumerate() {
        let Some(format) = prepared
            .heading_styles
            .get(index)
            .and_then(|style| style.as_ref())
        else {
            continue;
        };
        let level = index + 1;
        let size = format
            .size
            .map(scale_size)
            .unwrap_or_else(|| scale_size(prepared.font_size * scale));
        let weight = if format.bold { "bold" } else { "regular" };
        let style = if format.italic {
            ", style: \"italic\""
        } else {
            ""
        };
        let color = format
            .color
            .as_deref()
            .map(|color| format!(", fill: {}", resolve_color(color, prepared)))
            .unwrap_or_default();
        out.push_str(&format!(
            "#show heading.where(level: {level}): set text(size: {size}pt, weight: \"{weight}\"{style}{color})\n"
        ));
        let before = format
            .before
            .clone()
            .unwrap_or_else(|| format!("{above}em"));
        let after = format.after.clone().unwrap_or_else(|| format!("{below}em"));
        match format.rule.as_deref() {
            Some(rule) => {
                let stroke = format.color.as_deref().map_or_else(|| rule.to_owned(), |color| {
                    format!("{rule} + {}", resolve_color(color, prepared))
                });
                out.push_str(&format!(
                    "#show heading.where(level: {level}): it => block(above: {before}, below: {after})[#it\n#line(length: 100%, stroke: {stroke})]\n"
                ));
            }
            None => out.push_str(&format!(
                "#show heading.where(level: {level}): it => block(above: {before}, below: {after}, it)\n"
            )),
        }
        if format.smallcaps {
            out.push_str(&format!(
                "#show heading.where(level: {level}): it => smallcaps(it)\n"
            ));
        }
    }

    out.push_str("#show heading: set par(first-line-indent: 0pt)\n");
    out
}

/// Round a font size to two decimals so the generated source stays readable.
fn scale_size(size: f64) -> f64 {
    (size * 100.0).round() / 100.0
}

fn list_rules(prepared: &PreparedDocument) -> String {
    let default = ListStyle::default();
    let list = &prepared.list;
    let mut out = format!(
        "#set list(indent: {}, body-indent: {}, spacing: {}",
        list.indent, list.body_indent, list.spacing
    );
    match list.marker.as_deref().and_then(marker_expr) {
        Some(marker) => out.push_str(&format!(", marker: ([{marker}],)")),
        // LaTeX's three itemize levels: bullet, en dash, asterisk.
        None => out.push_str(", marker: ([•], [--], [\\*])"),
    }
    out.push_str(")\n");

    let numbering = list.numbering.clone().unwrap_or_else(|| "1.".into());
    out.push_str(&format!(
        "#set enum(indent: {}, body-indent: {}, spacing: {}, numbering: \"{numbering}\")\n",
        list.indent, list.body_indent, list.spacing
    ));

    // The Jake shim is a compact resume; only override geometry the author did
    // not customise.
    if prepared.shim == Shim::JakeResume && list == &default {
        out.push_str(
            "#set list(indent: 1.2em, body-indent: 0.45em, spacing: 0.18em)\n\
             #set enum(indent: 1.2em, body-indent: 0.45em, spacing: 0.18em)\n",
        );
    }
    out
}

fn marker_expr(marker: &str) -> Option<String> {
    let marker = marker.trim();
    let marker = marker
        .strip_prefix('$')
        .and_then(|m| m.strip_suffix('$'))
        .unwrap_or(marker)
        .trim();
    Some(match marker {
        "\\textbullet" | "\\bullet" | "•" => "•".into(),
        "--" | "–" | "\\textendash" | "\\endash" => "–".into(),
        "---" | "—" | "\\textemdash" | "\\emdash" => "—".into(),
        "*" | "\\ast" | "\\textasteriskcentered" => "*".into(),
        "\\star" | "\\bigstar" => "$star$".into(),
        "\\diamond" => "$diamond$".into(),
        "\\triangleright" | "\\blacktriangleright" => "$triangle.stroked.r$".into(),
        "\\checkmark" => "✓".into(),
        ">" | "\\textgreater" => "›".into(),
        "\\rightarrow" | "\\to" => "→".into(),
        other if !other.is_empty() && !other.contains('\\') => other.to_string(),
        _ => return None,
    })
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
         #show footnote.entry: set par(first-line-indent: 0pt)\n\
         #show ref: it => {\n  let f = it.element\n  if f != none and f.func() == figure and f.kind == \"bib\" {\n    link(f.location(), text(fill: rgb(\"#0b57d0\"), \"[\" + f.caption.body + \"]\"))\n  } else {\n    it\n  }\n}\n",
    );
    if prepared.hyperref {
        out.push_str("#show link: it => text(fill: rgb(\"#0b57d0\"), it)\n");
    }
    // Template defaults for paragraph and text metrics. These sit at the end of
    // the stylesheet so they win over the generic `article` rules, while
    // explicit `setspace`/`parskip` declarations (consumed into `prepared.par`)
    // are re-applied afterwards by `text_rules`.
    match prepared.shim {
        Shim::JakeResume => {
            out.push_str(
                "#set par(justify: false, leading: 0.58em, spacing: 0.55em, first-line-indent: 0pt)\n\
                 #set text(size: 10.5pt)\n",
            );
        }
        Shim::Ieee => {
            out.push_str(
                "#set text(size: 10pt)\n\
                 #set par(justify: true, leading: 0.58em, spacing: 0.5em, first-line-indent: 1em)\n\
                 #set enum(numbering: \"1)\")\n",
            );
        }
        Shim::Classic => {}
    }
    out
}

fn resolve_color(color: &str, prepared: &PreparedDocument) -> String {
    let color = color.trim();
    if color.starts_with("rgb(") {
        return color.to_string();
    }
    if prepared.colors.iter().any(|(name, _)| name == color) {
        format!("ferritex-color-{color}")
    } else {
        crate::preprocessor::parse_color_expression(color)
            .unwrap_or_else(|| "rgb(\"#000000\")".into())
    }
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
    use crate::preprocessor::{HeadingFormat, ListSpec, ParStyle, PreparedDocument, TableSpec};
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
            raw_open: vec![],
            raw_close: vec![],
            assets: HashMap::new(),
            colors: vec![],
            heading_styles: vec![],
            page_numbering: None,
            page_header: None,
            page_footer: None,
            headrule: None,
            par: ParStyle::default(),
            list: ListStyle::default(),
            font_family: FontFamily::Serif,
            table_inset: None,
            theorems: vec![],
            table_specs: Vec::<TableSpec>::new(),
            list_specs: Vec::<ListSpec>::new(),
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

    #[test]
    fn gobble_suppresses_page_numbers() {
        let mut p = prepared();
        p.page_numbering = Some("none".into());
        let typst = build_typst(&p, "Body");
        assert!(typst.contains("numbering: none"));
    }

    #[test]
    fn fancyhdr_sets_header_and_footer() {
        let mut p = prepared();
        p.page_header = Some("#align(right)[Title]".into());
        p.page_footer = Some("#align(center)[#counter(page).display()]".into());
        let typst = build_typst(&p, "Body");
        assert!(typst.contains("header: [#align(right)[Title]]"));
        assert!(typst.contains("footer: [#align(center)[#counter(page).display()]]"));
    }

    #[test]
    fn titlesec_overrides_heading_size_and_colour() {
        let mut p = prepared();
        p.colors = vec![("darkblue".into(), "rgb(\"#00008B\")".into())];
        p.heading_styles = vec![Some(HeadingFormat {
            size: Some(16.0),
            bold: true,
            color: Some("darkblue".into()),
            ..HeadingFormat::default()
        })];
        let typst = build_typst(&p, "Body");
        assert!(typst.contains("size: 16pt"));
        assert!(typst.contains("#let ferritex-color-darkblue = rgb(\"#00008B\")"));
        assert!(typst.contains("fill: ferritex-color-darkblue"));
    }

    #[test]
    fn sans_family_uses_inter() {
        let mut p = prepared();
        p.font_family = FontFamily::Sans;
        let typst = build_typst(&p, "Body");
        assert!(typst.contains("font: (\"Inter\""));
    }
}
