//! Container environments whose wrapper markup `tylax` cannot produce.
//!
//! The inner LaTeX stays in the document so it is converted normally; only the
//! environment boundaries become raw Typst sentinels. Verbatim environments are
//! the exception: their contents must never be interpreted as LaTeX.

use std::collections::HashMap;

use crate::error::{FerriError, Result};

use super::preamble::{inline_typst, is_typst_length, parse_color_expression, Style};
use super::{take_group, RawBlocks};

/// Rewrite container environments and return the theorem label table.
pub fn rewrite(
    body: &str,
    style: &Style,
    raw: &mut RawBlocks,
    warnings: &mut Vec<String>,
) -> Result<(String, HashMap<String, String>)> {
    let mut out = rewrite_paracol(body, style, raw)?;
    out = rewrite_multicols(&out, raw);
    let (out, labels) = rewrite_theorems(&out, style, raw, warnings);
    let out = rewrite_tcolorbox(&out, style, raw, warnings);
    let out = rewrite_minipages(&out, raw);
    let out = rewrite_scoped_colors(&out, style, raw, warnings);
    Ok((out, labels))
}

fn rewrite_scoped_colors(
    body: &str,
    style: &Style,
    raw: &mut RawBlocks,
    warnings: &mut Vec<String>,
) -> String {
    if !body.contains("\\color") {
        return body.to_owned();
    }
    static TOKEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"\\(?:(begin|end)\{(center|flushleft|flushright|quote|quotation)\}|(color)\b)",
        )
        .unwrap()
    });
    let mut scopes: Vec<(&str, Option<String>)> = Vec::new();
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0;
    for token in TOKEN.captures_iter(body) {
        let span = token.get(0).unwrap();
        if span.start() < cursor {
            continue;
        }
        match token.get(1).map(|m| m.as_str()) {
            Some("begin") => scopes.push((token.get(2).unwrap().as_str(), None)),
            Some("end") => {
                if scopes.last().is_some_and(|(env, _)| *env == &token[2]) {
                    if let Some((_, Some(close))) = scopes.pop() {
                        out.push_str(&body[cursor..span.start()]);
                        out.push_str(&close);
                        cursor = span.start();
                    }
                }
            }
            _ => {
                // Braced declarations belong to their group, not the surrounding environment.
                if body[..span.start()].trim_end().ends_with('{') {
                    continue;
                }
                let Some((_, active)) = scopes.last_mut() else {
                    continue;
                };
                let Some((name, end)) = take_group(body, span.end()) else {
                    continue;
                };
                let Some(color) = resolve_color(&name, style) else {
                    warnings.push(format!(
                        "colour `{name}` could not be applied to the environment"
                    ));
                    continue;
                };
                out.push_str(&body[cursor..span.start()]);
                if let Some(close) = active.take() {
                    out.push_str(&close);
                }
                let (open, close) =
                    raw.push_container(format!("#[#set text(fill: {color})\n"), "]");
                out.push_str(&open);
                *active = Some(close);
                cursor = end;
            }
        }
    }
    out.push_str(&body[cursor..]);
    out
}

/// Lower the common two-stream case. Repeated/synchronized switches require
/// TeX's independent page streams and must fall back rather than lose content.
fn rewrite_paracol(body: &str, style: &Style, raw: &mut RawBlocks) -> Result<String> {
    const BEGIN: &str = "\\begin{paracol}";
    let unsupported = || {
        FerriError::unsupported(
            "fast mode supports paracol with two columns and one plain switch",
            "environment:paracol",
            None,
            "Use engine=\"auto\" or engine=\"full\" for independent column streams.",
        )
    };
    if !body.contains(BEGIN) {
        return Ok(body.to_owned());
    }
    static SWITCH: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\\switchcolumn\b").unwrap());
    static RATIO: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\\columnratio\s*\{([^{}]*)\}").unwrap());
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0;
    let mut ratio = style.column_ratio.unwrap_or(0.5);
    while let Some(relative) = body[cursor..].find(BEGIN) {
        let start = cursor + relative;
        let prefix = &body[cursor..start];
        for caps in RATIO.captures_iter(prefix) {
            ratio = caps[1]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|r| *r > 0.0 && *r < 1.0)
                .ok_or_else(unsupported)?;
        }
        out.push_str(&RATIO.replace_all(prefix, ""));
        let (count, contents) = take_group(body, start + BEGIN.len()).ok_or_else(unsupported)?;
        let (close, end) =
            find_environment_end(body, contents, "paracol").ok_or_else(unsupported)?;
        let inner = &body[contents..close];
        let mut switches = SWITCH.find_iter(inner);
        let switch = switches.next().ok_or_else(unsupported)?;
        let right = &inner[switch.end()..];
        if count.trim() != "2"
            || switches.next().is_some()
            || inner.contains(BEGIN)
            || right.trim_start().starts_with(['*', '['])
            || inner.contains("\\columnratio")
        {
            return Err(unsupported());
        }
        let (open, close) = raw.push_container(
            format!(
                "#grid(columns: ({}fr, {}fr), gutter: 12pt, align: top)[\n",
                ratio,
                1.0 - ratio
            ),
            "\n]",
        );
        out.push_str(&open);
        out.push_str(&inner[..switch.start()]);
        out.push_str(&raw.push("\n][\n"));
        out.push_str(right);
        out.push_str(&close);
        cursor = end;
    }
    out.push_str(&body[cursor..]);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Verbatim
// ---------------------------------------------------------------------------

pub(super) fn rewrite_verbatim(body: &str, raw: &mut RawBlocks) -> String {
    // Only look for verbatim commands outside comments, then protect their
    // literal contents before comment removal and syntax validation.
    static TOKENS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\\begin\{lstlisting\}|\\(?:lstinline|verb)\b\*?|\\[^\n]|%[^\n]*")
            .unwrap()
    });
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0;
    while let Some(token) = TOKENS.find_at(body, cursor) {
        out.push_str(&body[cursor..token.start()]);
        cursor = token.end();
        if token.as_str() == "\\begin{lstlisting}" {
            let (_, content_start) = read_options(&body[cursor..]);
            if let Some(close) = body[cursor + content_start..].find("\\end{lstlisting}") {
                let end = cursor + content_start + close + "\\end{lstlisting}".len();
                out.push_str(&rewrite_lstlisting(&body[token.start()..end], raw));
                cursor = end;
                continue;
            }
        } else if token.as_str().starts_with("\\verb") || token.as_str().starts_with("\\lstinline")
        {
            let delimiter_start = cursor
                + if token.as_str().starts_with("\\lstinline") {
                    read_options(&body[cursor..]).1
                } else {
                    0
                };
            let line = body[delimiter_start..].split('\n').next().unwrap_or("");
            if let Some(delimiter) = line.chars().next().filter(|c| !c.is_whitespace()) {
                if let Some(close) = line[delimiter.len_utf8()..].find(delimiter) {
                    let end = delimiter_start + close + 2 * delimiter.len_utf8();
                    out.push_str(&rewrite_inline_verb(&body[token.start()..end], raw));
                    cursor = end;
                    continue;
                }
            }
        }
        out.push_str(token.as_str());
    }
    out.push_str(&body[cursor..]);
    out
}

fn rewrite_lstlisting(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = rest.find("\\begin{lstlisting}") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "\\begin{lstlisting}".len()..];
        let (options, content_start) = read_options(after);
        let Some(end_rel) = after[content_start..].find("\\end{lstlisting}") else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let content_end = content_start + end_rel;
        let content = &after[content_start..content_end];
        let mut rendered = String::new();
        let caption = options
            .iter()
            .find(|(k, _)| k == "caption")
            .map(|(_, v)| v.clone());
        let label = options
            .iter()
            .find(|(k, _)| k == "label")
            .map(|(_, v)| v.clone());
        let language = options
            .iter()
            .find(|(k, _)| k == "language")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let lang = language
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .to_ascii_lowercase();
        let lang = match lang.as_str() {
            "c++" | "cpp" => "cpp",
            "c#" | "csharp" => "csharp",
            "objective-c" | "objc" => "objc",
            other => other,
        };
        let fence = "`".repeat(longest_backtick_run(content).max(2) + 1);
        let mut code = String::from("\n");
        code.push_str(&fence);
        code.push_str(lang);
        code.push('\n');
        code.push_str(content.trim_matches('\n'));
        code.push('\n');
        code.push_str(&fence);
        code.push('\n');

        if caption.is_some() || label.is_some() {
            rendered.push_str("#figure(\n");
            rendered.push_str(&code);
            if let Some(caption) = caption {
                rendered.push_str(",\n  caption: [");
                rendered.push_str(&inline_typst(&caption));
                rendered.push(']');
            }
            rendered.push_str(",\n)");
            if let Some(label) = label {
                rendered.push_str(" <");
                rendered.push_str(&typst_label(&label));
                rendered.push('>');
            }
        } else {
            rendered = code;
        }
        out.push_str(&raw.push(rendered));
        rest = &after[content_end + "\\end{lstlisting}".len()..];
    }
    out.push_str(rest);
    out
}

fn rewrite_inline_verb(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = find_first_of(rest, &["\\lstinline", "\\verb"]) {
        let command = if rest[pos..].starts_with("\\lstinline") {
            "\\lstinline"
        } else {
            "\\verb"
        };
        out.push_str(&rest[..pos]);
        let after = &rest[pos + command.len()..];
        let mut cursor = 0usize;
        if after.starts_with('*') {
            cursor += 1;
        }
        if command == "\\lstinline" {
            let (_, consumed) = read_options(&after[cursor..]);
            cursor += consumed;
        }
        let Some(delimiter) = after[cursor..].chars().next() else {
            out.push_str(command);
            rest = after;
            continue;
        };
        let content_start = cursor + delimiter.len_utf8();
        let Some(end_rel) = after[content_start..].find(delimiter) else {
            out.push_str(command);
            rest = after;
            continue;
        };
        let content = &after[content_start..content_start + end_rel];
        out.push_str(&raw.push(format!("#raw({content:?})")));
        rest = &after[content_start + end_rel + delimiter.len_utf8()..];
    }
    out.push_str(rest);
    out
}

/// Earliest occurrence of any needle, so commands are rewritten in source order.
fn find_first_of(haystack: &str, needles: &[&str]) -> Option<usize> {
    needles
        .iter()
        .filter_map(|needle| haystack.find(needle))
        .min()
}

fn longest_backtick_run(src: &str) -> usize {
    let mut longest = 0usize;
    let mut current = 0usize;
    for ch in src.chars() {
        if ch == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

fn typst_label(label: &str) -> String {
    label
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// multicols*
// ---------------------------------------------------------------------------

fn rewrite_multicols(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0;
    while let Some(relative) = body[cursor..].find("\\begin{multicols") {
        let start = cursor + relative;
        let Some((env, after_env)) = take_group(body, start + "\\begin".len()) else {
            break;
        };
        out.push_str(&body[cursor..start]);
        let parsed = (|| {
            if !matches!(env.as_str(), "multicols" | "multicols*") {
                return None;
            }
            let (count, after_count) = take_group(body, after_env)?;
            let count = count
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=10).contains(n))?;
            if body[after_count..].trim_start().starts_with('[') {
                return None;
            }
            let (close, end) = find_environment_end(body, after_count, &env)?;
            Some((count, after_count, close, end))
        })();
        if let Some((count, after_count, close, end)) = parsed {
            let (open, close_token) =
                raw.push_container(format!("#columns({count}, gutter: 12pt)[\n"), "\n]");
            out.push_str(&open);
            let columnbreak = raw.push("\n#colbreak()\n");
            out.push_str(&body[after_count..close].replace("\\columnbreak", &columnbreak));
            out.push_str(&close_token);
            cursor = end;
        } else {
            out.push_str(&body[start..after_env]);
            cursor = after_env;
        }
    }
    out.push_str(&body[cursor..]);
    out
}

// ---------------------------------------------------------------------------
// Theorems and proofs
// ---------------------------------------------------------------------------

fn rewrite_theorems(
    body: &str,
    style: &Style,
    raw: &mut RawBlocks,
    warnings: &mut Vec<String>,
) -> (String, HashMap<String, String>) {
    let mut labels = HashMap::new();
    let mut counters: HashMap<String, usize> = HashMap::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut cursor = 0usize;

    let mut environments: Vec<(String, String)> = style
        .theorems
        .iter()
        .map(|(env, label)| (env.clone(), label.clone()))
        .collect();
    environments.push(("proof".into(), "Proof".into()));

    while let Some(pos) = body[cursor..].find("\\begin{") {
        let start = cursor + pos;
        let Some((env, after_env)) = take_group(body, start + "\\begin{".len() - 1) else {
            cursor = start + 1;
            continue;
        };
        let env = env.trim().to_string();
        let starred = env.ends_with('*');
        let base = env.trim_end_matches('*');
        let Some((printed, is_proof)) = environments
            .iter()
            .find(|(name, _)| name == base)
            .map(|(_, printed)| (printed.clone(), base == "proof"))
        else {
            cursor = after_env;
            continue;
        };
        let Some((content_end, end_end)) = find_environment_end(body, after_env, &env) else {
            cursor = after_env;
            continue;
        };

        // Optional `[Title]` immediately after `\begin{...}`.
        let mut content_start = after_env;
        let mut title = None;
        let skipped = skip_space(body, content_start);
        if body[skipped..].starts_with('[') {
            if let Some(close) = find_closing(body, skipped, '[', ']') {
                title = Some(body[skipped + 1..close].trim().to_string());
                content_start = close + 1;
            }
        }

        // Remove labels from the body and remember the printed reference.
        let mut number = None;
        if !starred && !is_proof {
            let counter = counters.entry(base.to_string()).or_insert(0);
            *counter += 1;
            number = Some(*counter);
        }
        let printed_ref = match number {
            Some(n) => format!("{printed} {n}"),
            None => printed.clone(),
        };
        for caps in LABEL_RE.captures_iter(&body[content_start..content_end]) {
            let whole = caps.get(0).unwrap();
            if let Some(label) = caps.get(1) {
                labels.insert(label.as_str().trim().to_string(), printed_ref.clone());
            }
            edits.push((
                content_start + whole.start(),
                content_start + whole.end(),
                String::new(),
            ));
        }

        let heading = match (number, title.as_deref()) {
            (Some(n), Some(title)) => format!("{printed} {n} ({})", inline_typst(title)),
            (Some(n), None) => format!("{printed} {n}"),
            (None, Some(title)) => format!("{printed} ({})", inline_typst(title)),
            (None, None) => printed,
        };
        let (open, close) = if is_proof {
            (
                format!(
                    "#block(above: 0.6em, below: 0.8em)[#set par(first-line-indent: 0pt)\n#emph[#text(weight: \"bold\", style: \"normal\")[{heading}.] "
                ),
                "]#h(1fr)$square.stroked$]".to_string(),
            )
        } else {
            (
                format!(
                    "#block(above: 0.8em, below: 0.8em)[#set par(first-line-indent: 0pt)\n#text(weight: \"bold\")[{heading}.] #emph["
                ),
                "]]".to_string(),
            )
        };
        let (open_marker, close_marker) = raw.push_container(open, close);
        edits.push((start, content_start, open_marker));
        edits.push((content_end, end_end, close_marker));

        if let Some(title) = title {
            if title.contains('\\') && !title.contains('$') {
                warnings.push(format!(
                    "theorem title `{title}` was rendered as plain text in fast mode"
                ));
            }
        }
        cursor = end_end;
    }

    (super::apply_edits(body, edits), labels)
}

static LABEL_RE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"\\label\s*\{([^}]*)\}").unwrap());

// ---------------------------------------------------------------------------
// tcolorbox
// ---------------------------------------------------------------------------

fn rewrite_tcolorbox(
    body: &str,
    style: &Style,
    raw: &mut RawBlocks,
    _warnings: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = rest.find("\\begin{tcolorbox}") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "\\begin{tcolorbox}".len()..];
        let (options, content_start) = read_options(after);
        let Some(end_rel) = after[content_start..].find("\\end{tcolorbox}") else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let content_end = content_start + end_rel;
        let mut map = HashMap::new();
        for (key, value) in options {
            map.insert(key, value);
        }
        let title = map.get("title").cloned();
        let colback = map
            .get("colback")
            .and_then(|v| resolve_color(v, style))
            .unwrap_or_else(|| "rgb(\"#ffffff\")".into());
        let colframe = map
            .get("colframe")
            .and_then(|v| resolve_color(v, style))
            .unwrap_or_else(|| "rgb(\"#000000\")".into());
        let coltitle = map
            .get("coltitle")
            .and_then(|v| resolve_color(v, style))
            .unwrap_or_else(|| "rgb(\"#000000\")".into());
        let boxrule = map
            .get("boxrule")
            .filter(|v| is_typst_length(v))
            .cloned()
            .unwrap_or_else(|| "0.5pt".into());
        let arc = map
            .get("arc")
            .filter(|v| is_typst_length(v))
            .cloned()
            .unwrap_or_else(|| "2pt".into());
        let left = map
            .get("left")
            .filter(|v| is_typst_length(v))
            .cloned()
            .unwrap_or_else(|| "6pt".into());
        let top = map
            .get("top")
            .filter(|v| is_typst_length(v))
            .cloned()
            .unwrap_or_else(|| "6pt".into());
        let bottom = map
            .get("bottom")
            .filter(|v| is_typst_length(v))
            .cloned()
            .unwrap_or_else(|| top.clone());

        let mut open = format!(
            "#block(width: 100%, fill: {colback}, stroke: {boxrule} + {colframe}, radius: {arc}, inset: (left: {left}, right: {left}, top: {top}, bottom: {bottom}), above: 0.8em, below: 0.8em)[#set par(first-line-indent: 0pt)\n"
        );
        if let Some(title) = title {
            open.push_str(&format!(
                "#text(weight: \"bold\", fill: {coltitle})[{}]#v(0.4em)",
                inline_typst(&title)
            ));
        }
        let (open_marker, close_marker) = raw.push_container(open, "]");
        out.push_str(&open_marker);
        out.push_str(&after[content_start..content_end]);
        out.push_str(&close_marker);
        rest = &after[content_end + "\\end{tcolorbox}".len()..];
    }
    out.push_str(rest);
    out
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
// Minipages
// ---------------------------------------------------------------------------

struct MiniPage {
    start: usize,
    end: usize,
    width: String,
    align: String,
    content_start: usize,
    content_end: usize,
}

fn rewrite_minipages(body: &str, raw: &mut RawBlocks) -> String {
    let mut pages = Vec::new();
    let mut cursor = 0usize;
    while let Some(pos) = body[cursor..].find("\\begin{minipage}") {
        let start = cursor + pos;
        let after = &body[start + "\\begin{minipage}".len()..];
        let (position, after_position) = read_optional_group(after);
        let Some((width, after_width)) = take_group(after, after_position) else {
            cursor = start + "\\begin{minipage}".len();
            continue;
        };
        let Some((content_end, end_end)) = find_environment_end(
            body,
            start + "\\begin{minipage}".len() + after_width,
            "minipage",
        ) else {
            cursor = start + "\\begin{minipage}".len();
            continue;
        };
        pages.push(MiniPage {
            start,
            end: end_end,
            width: width_expr(&width),
            align: match position.trim() {
                "t" => "top".into(),
                "b" => "bottom".into(),
                _ => "horizon".into(),
            },
            content_start: start + "\\begin{minipage}".len() + after_width,
            content_end,
        });
        cursor = end_end;
    }
    if pages.is_empty() {
        return body.to_string();
    }

    // Group consecutive minipages separated only by fill commands.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        if let Some(last) = groups.last_mut() {
            let previous = &pages[*last.last().unwrap()];
            let between = &body[previous.end..page.start];
            if is_minipage_separator(between) {
                last.push(index);
                continue;
            }
        }
        groups.push(vec![index]);
    }

    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for group in groups {
        let first = &pages[group[0]];
        let last = &pages[*group.last().unwrap()];
        let mut replacement = String::new();
        if group.len() == 1 {
            let (open, close) = raw.push_container(format!("#box(width: {})[", first.width), "]");
            replacement.push_str(&open);
            replacement.push_str(&body[first.content_start..first.content_end]);
            replacement.push_str(&close);
        } else {
            let columns = group
                .iter()
                .map(|i| pages[*i].width.clone())
                .collect::<Vec<_>>()
                .join(", ");
            let align = &first.align;
            let (open, close) = raw.push_container(
                format!("#grid(columns: ({columns}), gutter: 12pt, align: {align})[\n"),
                "\n]",
            );
            let separator = raw.push("\n][\n");
            replacement.push_str(&open);
            for (offset, index) in group.iter().enumerate() {
                let page = &pages[*index];
                if offset > 0 {
                    replacement.push_str(&separator);
                }
                replacement.push_str(&body[page.content_start..page.content_end]);
            }
            replacement.push_str(&close);
        }
        edits.push((first.start, last.end, replacement));
    }

    super::apply_edits(body, edits)
}

fn is_minipage_separator(src: &str) -> bool {
    let mut rest = src.trim();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("\\hfill") {
            rest = after.trim_start();
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\hspace") {
            let after = after.trim_start();
            if let Some(inner) = after.strip_prefix('{') {
                if let Some(end) = inner.find('}') {
                    let value = inner[..end].trim();
                    if value == "\\fill" || value == "\\stretch{1}" {
                        rest = inner[end + 1..].trim_start();
                        continue;
                    }
                }
            }
        }
        if let Some(after) = rest.strip_prefix("\\quad") {
            rest = after.trim_start();
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\qquad") {
            rest = after.trim_start();
            continue;
        }
        if let Some(after) = rest.strip_prefix('~') {
            rest = after.trim_start();
            continue;
        }
        return false;
    }
    true
}

fn width_expr(width: &str) -> String {
    let width = width.trim();
    for base in ["\\linewidth", "\\textwidth", "\\columnwidth"] {
        if let Some(prefix) = width.strip_suffix(base) {
            if prefix.trim().is_empty() {
                return "100%".into();
            }
            if let Ok(factor) = prefix.trim().parse::<f64>() {
                return format!("{}%", (factor * 100.0 * 1000.0).round() / 1000.0);
            }
        }
    }
    if is_typst_length(width) {
        width.to_string()
    } else {
        "48%".into()
    }
}

// ---------------------------------------------------------------------------
// Option parsing
// ---------------------------------------------------------------------------

/// Read an optional `[...]` group, returning its key/value options and the
/// number of bytes consumed.
fn read_options(src: &str) -> (Vec<(String, String)>, usize) {
    let skipped = skip_space(src, 0);
    if !src[skipped..].starts_with('[') {
        return (Vec::new(), 0);
    }
    let Some(close) = find_closing(src, skipped, '[', ']') else {
        return (Vec::new(), 0);
    };
    let raw = &src[skipped + 1..close];
    let mut options = Vec::new();
    for part in split_options(raw) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (key, value) = part
            .split_once('=')
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .unwrap_or_else(|| (part.to_string(), String::new()));
        options.push((key, value));
    }
    (options, close + 1)
}

fn split_options(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut in_math = false;
    for ch in src.chars() {
        match ch {
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            '$' => in_math = !in_math,
            ',' if depth == 0 && !in_math => {
                out.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    out.push(current);
    out
}

fn read_optional_group(src: &str) -> (String, usize) {
    let skipped = skip_space(src, 0);
    if src[skipped..].starts_with('[') {
        if let Some(close) = find_closing(src, skipped, '[', ']') {
            return (src[skipped + 1..close].trim().to_string(), close + 1);
        }
    }
    (String::new(), 0)
}

fn skip_space(src: &str, mut i: usize) -> usize {
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn find_closing(src: &str, open: usize, left: char, right: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = open;
    for c in src[open..].chars() {
        if c == '\\' {
            i += c.len_utf8();
            if let Some(next) = src[i..].chars().next() {
                i += next.len_utf8();
            }
            continue;
        }
        if c == left {
            depth += 1;
        } else if c == right {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += c.len_utf8();
    }
    None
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
