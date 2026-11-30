//! Tabular lowering.
//!
//! `tylax` turns every `|` in a column specification into an extra column, and
//! it leaks `\rowcolor` arguments into the first cell. This module parses the
//! real geometry before conversion, simplifies the specification for `tylax`,
//! and then applies the captured widths, rules, alignment, and cell colours to
//! the generated Typst `#table` blocks.

use std::sync::LazyLock;

use regex::Regex;

use super::preamble::{parse_color_expression, ColumnWidth, Style, TableSpec};
use super::{extract_braced, take_group};

/// Rewrite tabular environments and return their geometry in source order.
pub fn rewrite(body: &str, style: &Style, warnings: &mut Vec<String>) -> (String, Vec<TableSpec>) {
    let mut specs = Vec::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut cursor = 0usize;

    static BEGIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\begin\{(?:tabularx?|tabular\*|longtable)\}").unwrap());
    while let Some(found) = BEGIN.find_at(body, cursor) {
        let start = found.start();
        let tail = &body[start..];
        let (env, head_len) = if tail.starts_with("\\begin{tabularx}") {
            ("tabularx", "\\begin{tabularx}".len())
        } else if tail.starts_with("\\begin{tabular*}") {
            ("tabular*", "\\begin{tabular*}".len())
        } else if tail.starts_with("\\begin{tabular}") {
            ("tabular", "\\begin{tabular}".len())
        } else if tail.starts_with("\\begin{longtable}") {
            ("longtable", "\\begin{longtable}".len())
        } else {
            cursor = start + "\\begin{tabular".len();
            continue;
        };

        let mut cursor_after = start + head_len;
        // Optional position.
        cursor_after = skip_optional(body, cursor_after);
        // tabularx / tabular* take a width argument before the specification.
        if env == "tabularx" || env == "tabular*" {
            let Some((_width, after_width)) = take_group(body, cursor_after) else {
                cursor = cursor_after;
                continue;
            };
            cursor_after = skip_optional(body, after_width);
        }
        let Some((spec, after_spec)) = take_group(body, cursor_after) else {
            cursor = cursor_after;
            continue;
        };
        let Some((content_end, end_end)) = find_environment_end(body, after_spec, env) else {
            cursor = after_spec;
            continue;
        };

        let (columns, vlines, align) = parse_column_spec(&spec);
        if columns.is_empty() {
            cursor = after_spec;
            continue;
        }

        let simple = "l".repeat(columns.len());
        edits.push((cursor_after, after_spec, format!("{{{simple}}}")));

        let mut table = TableSpec {
            columns,
            vlines,
            align,
            row_colors: Vec::new(),
            cell_colors: Vec::new(),
        };
        collect_cell_colors(
            &body[after_spec..content_end],
            after_spec,
            style,
            &mut table,
            &mut edits,
            warnings,
        );
        if table
            .columns
            .iter()
            .any(|width| *width != ColumnWidth::Auto)
        {
            pad_short_rows(
                &body[after_spec..content_end],
                after_spec,
                table.columns.len(),
                &mut edits,
            );
        }
        specs.push(table);
        cursor = end_end;
    }

    let mut out = String::with_capacity(body.len());
    edits.sort_by_key(|(start, end, _)| (*start, *end));
    let mut previous = 0;
    for (start, end, replacement) in edits {
        if start < previous {
            continue;
        }
        out.push_str(&body[previous..start]);
        out.push_str(&replacement);
        previous = end;
    }
    out.push_str(&body[previous..]);
    (out, specs)
}

fn pad_short_rows(
    content: &str,
    base: usize,
    columns: usize,
    edits: &mut Vec<(usize, usize, String)>,
) {
    let mut i = 0;
    let mut depth = 0usize;
    let mut cells = 1usize;
    let mut row_start = 0;
    while i < content.len() {
        let tail = &content[i..];
        if depth == 0 && tail.starts_with("\\\\") {
            if cells < columns && i > row_start && !content[row_start..i].trim().is_empty() {
                edits.push((base + i, base + i, " & ".repeat(columns - cells)));
            }
            i += 2;
            row_start = i;
            cells = 1;
        } else if depth == 0 && tail.starts_with("\\multicolumn") {
            if let Some((span, end)) = take_group(content, i + "\\multicolumn".len()) {
                cells = cells
                    .saturating_add(span.trim().parse::<usize>().unwrap_or(1).saturating_sub(1));
                i = end;
            } else {
                i += "\\multicolumn".len();
            }
        } else {
            let mut chars = tail.chars();
            let ch = chars.next().unwrap();
            i += ch.len_utf8();
            match ch {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '&' if depth == 0 => cells += 1,
                '\\' => i += chars.next().map_or(0, char::len_utf8),
                _ => {}
            }
        }
    }
}

fn skip_optional(src: &str, mut i: usize) -> usize {
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b'[') {
        return i;
    }
    let mut depth = 0i32;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    i
}

/// Parse `{l|p{0.5\linewidth}|c}` into widths, vertical rule positions, and
/// per-column alignment.
fn parse_column_spec(spec: &str) -> (Vec<ColumnWidth>, Vec<usize>, Vec<String>) {
    let mut columns = Vec::new();
    let mut vlines = Vec::new();
    let mut align = Vec::new();
    parse_spec_into(spec, &mut columns, &mut vlines, &mut align, 0);
    vlines.sort_unstable();
    vlines.dedup();
    (columns, vlines, align)
}

fn parse_spec_into(
    spec: &str,
    columns: &mut Vec<ColumnWidth>,
    vlines: &mut Vec<usize>,
    align: &mut Vec<String>,
    depth: usize,
) {
    if depth >= 16 {
        return;
    }
    let mut i = 0usize;
    let bytes = spec.as_bytes();
    while i < bytes.len() && columns.len() < 256 {
        match bytes[i] {
            b'|' => {
                vlines.push(columns.len());
                i += 1;
            }
            b'@' | b'!' | b'>' | b'<' => {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if bytes.get(i) == Some(&b'{') {
                    if let Some((_, end)) = extract_braced(spec, i) {
                        i = end;
                    } else {
                        i += 1;
                    }
                }
            }
            b'*' => {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let Some((count, after_count)) = take_group(spec, i) else {
                    i += 1;
                    continue;
                };
                i = after_count;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let Some((sub, after_sub)) = take_group(spec, i) else {
                    i += 1;
                    continue;
                };
                let count = count.trim().parse::<usize>().unwrap_or(1).min(64);
                let mut unit_columns = Vec::new();
                let mut unit_lines = Vec::new();
                let mut unit_align = Vec::new();
                parse_spec_into(
                    &sub,
                    &mut unit_columns,
                    &mut unit_lines,
                    &mut unit_align,
                    depth + 1,
                );
                for _ in 0..count {
                    if columns.len() + unit_columns.len() > 256 {
                        break;
                    }
                    vlines.extend(unit_lines.iter().map(|line| columns.len() + line));
                    columns.extend_from_slice(&unit_columns);
                    align.extend_from_slice(&unit_align);
                }
                i = after_sub;
            }
            b'p' | b'm' | b'b' => {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if bytes.get(i) == Some(&b'{') {
                    if let Some((width, end)) = extract_braced(spec, i) {
                        columns.push(width_width(&width));
                        align.push("left".into());
                        i = end;
                    } else {
                        i += 1;
                    }
                }
            }
            b'X' => {
                columns.push(ColumnWidth::Fr(1.0));
                align.push("left".into());
                i += 1;
            }
            b'L' | b'C' | b'R' => {
                columns.push(ColumnWidth::Auto);
                align.push(match bytes[i] {
                    b'C' => "center".into(),
                    b'R' => "right".into(),
                    _ => "left".into(),
                });
                i += 1;
            }
            b'S' => {
                columns.push(ColumnWidth::Auto);
                align.push("right".into());
                i += 1;
                // Optional `[table-format=...]`.
                i = skip_optional(spec, i);
            }
            b'l' => {
                columns.push(ColumnWidth::Auto);
                align.push("left".into());
                i += 1;
            }
            b'c' => {
                columns.push(ColumnWidth::Auto);
                align.push("center".into());
                i += 1;
            }
            b'r' => {
                columns.push(ColumnWidth::Auto);
                align.push("right".into());
                i += 1;
            }
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            _ => i += 1,
        }
    }
}

fn width_width(width: &str) -> ColumnWidth {
    let width = width.trim();
    for base in [
        "\\linewidth",
        "\\textwidth",
        "\\columnwidth",
        "\\hsize",
        "\\paperwidth",
    ] {
        if let Some(prefix) = width.strip_suffix(base) {
            if prefix.trim().is_empty() {
                return ColumnWidth::Fraction(1.0);
            }
            if let Ok(factor) = prefix.trim().parse::<f64>() {
                return ColumnWidth::Fraction(factor);
            }
        }
    }
    if super::preamble::is_typst_length(width) {
        ColumnWidth::Fixed(width.to_string())
    } else {
        ColumnWidth::Auto
    }
}

fn collect_cell_colors(
    content: &str,
    offset: usize,
    style: &Style,
    table: &mut TableSpec,
    edits: &mut Vec<(usize, usize, String)>,
    warnings: &mut Vec<String>,
) {
    if !(content.contains("\\rowcolor") || content.contains("\\cellcolor")) {
        return;
    }
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\(rowcolor|cellcolor)\s*(?:\[([^\]]*)\])?\s*(\{)|\\\\|\\[^\n]|[{}&]").unwrap()
    });
    let (mut row, mut column, mut depth, mut cursor) = (0, 0, 0usize, 0);
    while let Some(caps) = TOKENS.captures_at(content, cursor) {
        let token = caps.get(0).unwrap();
        cursor = token.end();
        match token.as_str() {
            "\\\\" if depth == 0 => {
                row += 1;
                column = 0;
            }
            "&" if depth == 0 => column += 1,
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            _ => {
                let Some(command) = caps.get(1) else {
                    continue;
                };
                let Some((color, end)) = extract_braced(content, cursor - 1) else {
                    continue;
                };
                let color_expr = caps.get(2).map_or_else(
                    || resolve_color(&color, style),
                    |m| super::preamble::parse_color_spec(m.as_str().trim(), &color),
                );
                if let Some(expr) = color_expr {
                    if command.as_str() == "rowcolor" {
                        table.row_colors.push((row, expr));
                    } else {
                        table.cell_colors.push((row, column, expr));
                    }
                } else {
                    warnings.push(format!(
                        "table colour `{}` could not be resolved; no fill was applied",
                        color.trim()
                    ));
                }
                edits.push((offset + token.start(), offset + end, String::new()));
                cursor = end;
            }
        }
    }
}

fn resolve_color(src: &str, style: &Style) -> Option<String> {
    let src = src.trim();
    if src.is_empty() {
        return None;
    }
    if let Some((_, value)) = style.colors.iter().find(|(name, _)| name == src) {
        return Some(value.clone());
    }
    parse_color_expression(src)
}

// ---------------------------------------------------------------------------
// Applying captured geometry to generated Typst
// ---------------------------------------------------------------------------

/// Apply table geometry to the generated Typst source.
pub fn apply_specs(typst: &str, specs: &[TableSpec], inset: Option<&str>) -> String {
    if specs.is_empty() {
        return typst.to_string();
    }
    let mut out = String::with_capacity(typst.len());
    let mut rest = typst;
    let mut index = 0usize;

    while let Some(pos) = rest.find("#table(") {
        out.push_str(&rest[..pos]);
        let block = &rest[pos..];
        let Some(end) = find_table_end(block) else {
            out.push_str(block);
            return out;
        };
        let Some(spec) = specs.get(index) else {
            out.push_str(&block[..end]);
            rest = &block[end..];
            continue;
        };
        index += 1;
        out.push_str(&render_table(&block[..end], spec, inset));
        rest = &block[end..];
    }
    out.push_str(rest);
    out
}

/// Find the closing `)` line of a `#table(...)` call.
fn find_table_end(block: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in block.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if offset > 0 && trimmed.starts_with(')') {
            return Some(offset + line.len());
        }
        offset += line.len();
    }
    None
}

fn render_table(block: &str, spec: &TableSpec, inset: Option<&str>) -> String {
    let columns = spec
        .columns
        .iter()
        .map(|column| match column {
            ColumnWidth::Auto => "auto".to_string(),
            ColumnWidth::Fraction(value) => {
                format!("{}%", (value * 100.0 * 1000.0).round() / 1000.0)
            }
            ColumnWidth::Fr(value) => format!("{value}fr"),
            ColumnWidth::Fixed(value) => value.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let align = spec
        .align
        .iter()
        .map(|a| a.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let mut fill = String::new();
    for (row, column, color) in spec.cell_colors.iter().rev() {
        fill.push_str(&format!(
            "if x == {column} and y == {row} {{ {color} }} else "
        ));
    }
    for (row, color) in spec.row_colors.iter().rev() {
        fill.push_str(&format!("if y == {row} {{ {color} }} else "));
    }

    let mut out = String::with_capacity(block.len() + 128);
    for line in block.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("columns:") {
            let comma = if spec.columns.len() == 1 { "," } else { "" };
            out.push_str(&format!("    columns: ({columns}{comma}),\n"));
            if !fill.is_empty() {
                out.push_str(&format!("    fill: (x, y) => {fill} {{ none }},\n"));
            }
            if let Some(inset) = inset {
                out.push_str(&format!("    inset: {inset},\n"));
            }
            if spec.columns.iter().any(|width| *width != ColumnWidth::Auto)
                && !block
                    .lines()
                    .any(|line| line.trim_start().starts_with("stroke:"))
            {
                out.push_str("    stroke: none,\n");
            }
            for x in &spec.vlines {
                out.push_str(&format!("    table.vline(x: {x}),\n"));
            }
            continue;
        }
        if trimmed.starts_with("align:") {
            let comma = if spec.align.len() == 1 { "," } else { "" };
            out.push_str(&format!("    align: ({align}{comma}),\n"));
            continue;
        }
        if trimmed.starts_with("table.vline(") {
            continue;
        }
        out.push_str(line);
    }
    out
}

fn find_environment_end(body: &str, from: usize, env: &str) -> Option<(usize, usize)> {
    let open = format!("\\begin{{{env}}}");
    let close = format!("\\end{{{env}}}");
    let mut depth = 1usize;
    let mut cursor = from;
    while depth > 0 {
        let next_open = body[cursor..].find(&open).map(|p| cursor + p);
        let next_close = body[cursor..].find(&close).map(|p| cursor + p);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                cursor = o + open.len();
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some((c, c + close.len()));
                }
                cursor = c + close.len();
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_widths_rules_and_alignment() {
        let (columns, vlines, align) = parse_column_spec("|p{0.7\\linewidth}|c|r|");
        assert_eq!(columns.len(), 3);
        assert_eq!(columns[0], ColumnWidth::Fraction(0.7));
        assert_eq!(vlines, vec![0, 1, 2, 3]);
        assert_eq!(align, vec!["left", "center", "right"]);
    }

    #[test]
    fn expands_starred_specs() {
        let (columns, _, _) = parse_column_spec("*{3}{c}");
        assert_eq!(columns.len(), 3);
    }

    #[test]
    fn removes_vlines_and_applies_widths() {
        let spec = TableSpec {
            columns: vec![ColumnWidth::Fraction(0.7), ColumnWidth::Fraction(0.2)],
            vlines: vec![0, 1, 2],
            align: vec!["left".into(), "left".into()],
            row_colors: vec![(1, "rgb(\"#d3d3d3\")".into())],
            cell_colors: vec![],
        };
        let typst = "#table(\n    columns: (auto, auto, auto, auto),\n    stroke: none,\n    table.vline(x: 0),\n    table.vline(x: 2),\n    align: (left, left, left, left),\n    [A], [B],\n)\n";
        let out = apply_specs(typst, &[spec], Some("4pt"));
        assert!(out.contains("columns: (70%, 20%)"));
        assert!(out.contains("align: (left, left)"));
        assert!(out.contains("table.vline(x: 0)"));
        assert!(!out.contains("table.vline(x: 4)"));
        assert!(out.contains("fill: (x, y) => if y == 1 { rgb(\"#d3d3d3\") } else  { none }"));
        assert!(out.contains("inset: 4pt"));
    }
}
