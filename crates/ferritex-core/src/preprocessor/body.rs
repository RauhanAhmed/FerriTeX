//! Body-level rewrites for commands `tylax` drops, mangles, or cannot express.
//!
//! Every rewrite here is local and deterministic. Commands that need their
//! argument converted by `tylax` are wrapped in raw Typst *sentinels* rather
//! than reimplemented: the LaTeX content stays in place, so it still goes
//! through the converter exactly once.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::preamble::{is_typst_length, parse_color_expression, sanitize_ident, Style};
use super::{extract_braced, take_group, RawBlocks};

/// The three list environments FerriTeX styles explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Itemize,
    Enumerate,
    Description,
}

/// Per-environment list options captured from `enumitem`.
#[derive(Debug, Clone, PartialEq)]
pub struct ListSpec {
    pub kind: ListKind,
    /// Typst numbering pattern for `enumerate`, such as `"(a)"`.
    pub numbering: Option<String>,
    /// Typst marker content for `itemize`, such as `[--]`.
    pub marker: Option<String>,
    pub indent: Option<String>,
    pub body_indent: Option<String>,
    pub spacing: Option<String>,
    pub start: Option<u32>,
}

/// Rewrite the body and return the list options in source order.
pub fn rewrite(
    body: &str,
    style: &Style,
    theorem_labels: &HashMap<String, String>,
    raw: &mut RawBlocks,
    warnings: &mut Vec<String>,
) -> (String, Vec<ListSpec>) {
    let mut out = body.to_string();

    out = strip_declarations(&out, raw);
    out = rewrite_display_math(&out);
    out = rewrite_linebreak_spacing(&out);
    out = rewrite_skips(&out);
    out = rewrite_control_space(&out);
    out = rewrite_footnotes(&out);
    out = rewrite_makecell(&out);
    out = rewrite_today(&out);
    out = rewrite_quotes(&out);
    out = rewrite_checkmark(&out);
    out = rewrite_siunitx(&out, raw);
    out = rewrite_fontawesome(&out, raw, warnings);
    out = rewrite_cites(&out, warnings);
    out = rewrite_references(&out, theorem_labels, warnings);
    out = rewrite_colors(&rewrite_color_groups(&out), style, warnings);
    out = rewrite_inline_scripts(&out, raw);
    out = rewrite_text_family(&out, raw);

    let (out, lists) = rewrite_lists(&out, style, raw, warnings);
    (out, lists)
}

// ---------------------------------------------------------------------------
// Declarations already consumed by the preamble parser
// ---------------------------------------------------------------------------

fn strip_declarations(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = body.to_string();

    // Page counter changes become a Typst counter update.
    static SETCOUNTER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\setcounter\s*\{\s*page\s*\}\s*\{\s*(\d+)\s*\}").unwrap());
    let mut counter_replacements = Vec::new();
    for caps in SETCOUNTER.captures_iter(&out) {
        let whole = caps.get(0).unwrap();
        let value = caps.get(1).unwrap().as_str();
        counter_replacements.push((
            whole.start(),
            whole.end(),
            raw.push(format!("#counter(page).update({value})")),
        ));
    }
    if !counter_replacements.is_empty() {
        out = super::apply_edits(&out, counter_replacements);
    }

    // Declarations consumed by the preamble parser. Their arguments are
    // stripped too, otherwise the values leak into the rendered text.
    for command in [
        "\\newtheorem",
        "\\titleformat",
        "\\titlespacing",
        "\\setlist",
        "\\definecolor",
        "\\colorlet",
        "\\pagenumbering",
        "\\pagestyle",
        "\\thispagestyle",
        "\\addcontentsline",
        "\\addtocontents",
        "\\bibliographystyle",
        "\\markboth",
        "\\markright",
        "\\makeatletter",
        "\\makeatother",
        "\\setlength",
    ] {
        out = remove_command_with_args(&out, command);
    }

    // Only these two `\renewcommand` forms are layout declarations; a general
    // `\renewcommand` may define a macro the document still needs.
    static RENEW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\renewcommand\*?\s*\{\s*\\(?:arraystretch|familydefault)\s*\}\s*\{[^}]*\}")
            .unwrap()
    });
    out = RENEW.replace_all(&out, "").into_owned();

    out
}

/// Remove `command{...}{...}` with up to three braced arguments.
fn remove_command_with_args(src: &str, command: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(pos) = rest.find(command) {
        // Do not match a longer control word, e.g. `\setlist` in `\setlisting`.
        let after = &rest[pos + command.len()..];
        if after
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic())
            .unwrap_or(false)
        {
            out.push_str(&rest[..pos + command.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..pos]);
        let mut cursor = pos + command.len();
        if rest[cursor..].starts_with('*') {
            cursor += 1;
        }
        // Optional arguments.
        loop {
            let skipped = skip_space(rest, cursor);
            if rest[skipped..].starts_with('[') {
                if let Some(end) = find_closing(rest, skipped, '[', ']') {
                    cursor = end + 1;
                    continue;
                }
            }
            break;
        }
        let mut consumed = 0;
        while consumed < 6 {
            let skipped = skip_space(rest, cursor);
            if rest[skipped..].starts_with('{') {
                if let Some((_, end)) = extract_braced(rest, skipped) {
                    cursor = end;
                    consumed += 1;
                    continue;
                }
            }
            break;
        }
        if consumed == 0 {
            // Not a declaration after all; keep the command name.
            out.push_str(&rest[pos..cursor]);
        }
        rest = &rest[cursor..];
    }
    out.push_str(rest);
    out
}

fn skip_space(src: &str, mut i: usize) -> usize {
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Find the closing delimiter, honouring nesting and backslash escapes.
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

// ---------------------------------------------------------------------------
// Math delimiters and spacing
// ---------------------------------------------------------------------------

/// `\[...\]` is unnumbered display math in LaTeX. `tylax` emits a bare block
/// equation, which FerriTeX numbers globally, so route it through
/// `equation*` to keep it unnumbered.
fn rewrite_display_math(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("\\[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("\\]") {
            out.push_str("\\begin{equation*}");
            out.push_str(&after[..end]);
            out.push_str("\\end{equation*}");
            rest = &after[end + 2..];
        } else {
            out.push_str("\\[");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn rewrite_linebreak_spacing(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    let bytes = body.as_bytes();
    let mut math = false;
    let mut math_env_depth = 0usize;

    while i < bytes.len() {
        let rest = &body[i..];
        if rest.starts_with("\\begin{") {
            if let Some((env, end)) = take_group(rest, "\\begin{".len() - 1) {
                if is_math_env(&env) {
                    math_env_depth += 1;
                }
                out.push_str(&rest[..end]);
                i += end;
                continue;
            }
        }
        if rest.starts_with("\\end{") {
            if let Some((env, end)) = take_group(rest, "\\end{".len() - 1) {
                if is_math_env(&env) && math_env_depth > 0 {
                    math_env_depth -= 1;
                }
                out.push_str(&rest[..end]);
                i += end;
                continue;
            }
        }
        if bytes[i] == b'$' && (i == 0 || bytes[i - 1] != b'\\') {
            math = !math;
            out.push('$');
            i += 1;
            continue;
        }
        if rest.starts_with("\\\\") {
            // Consume both backslashes together so the second one is never
            // mistaken for the `\ ` control space.
            let mut cursor = i + 2;
            if bytes.get(cursor) == Some(&b'*') {
                cursor += 1;
            }
            if !math && math_env_depth == 0 {
                let skipped = skip_space(body, cursor);
                if bytes.get(skipped) == Some(&b'[') {
                    if let Some(close) = find_closing(body, skipped, '[', ']') {
                        let length = body[skipped + 1..close].trim();
                        if is_typst_length(length) {
                            out.push_str("\\\\\\vspace{");
                            out.push_str(length);
                            out.push('}');
                            i = close + 1;
                            continue;
                        }
                    }
                }
            }
            out.push_str(&body[i..cursor]);
            i = cursor;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_math_env(env: &str) -> bool {
    matches!(
        env.trim(),
        "equation"
            | "equation*"
            | "align"
            | "align*"
            | "aligned"
            | "gather"
            | "gather*"
            | "gathered"
            | "multline"
            | "multline*"
            | "split"
            | "cases"
            | "matrix"
            | "pmatrix"
            | "bmatrix"
            | "vmatrix"
            | "Vmatrix"
            | "smallmatrix"
            | "array"
            | "eqnarray"
            | "eqnarray*"
    )
}

fn rewrite_skips(body: &str) -> String {
    body.replace("\\vspace*", "\\vspace")
        .replace("\\smallskip", "\\vspace{3pt}")
        .replace("\\medskip", "\\vspace{6pt}")
        .replace("\\bigskip", "\\vspace{12pt}")
        .replace("\\dotfill", "\\hspace{\\fill}")
        .replace("\\hrulefill", "\\hspace{\\fill}")
        .replace("\\vfill", "\\vspace{\\fill}")
}

fn rewrite_control_space(body: &str) -> String {
    // `\ ` is a LaTeX control space, but `\\ ` is a line break followed by a
    // space. Walk the string so an escaped backslash never matches.
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    let bytes = body.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let next = bytes.get(i + 1);
            if next == Some(&b'\\') {
                out.push_str("\\\\");
                i += 2;
                continue;
            }
            if next == Some(&b' ') {
                out.push('~');
                i += 2;
                continue;
            }
            if next == Some(&b'\n') {
                // A backslash before a newline is a control space in LaTeX.
                out.push('~');
                i += 2;
                continue;
            }
            out.push('\\');
            i += 1;
            continue;
        }
        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ---------------------------------------------------------------------------
// Footnotes
// ---------------------------------------------------------------------------

fn rewrite_footnotes(body: &str) -> String {
    static MARK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\footnotemark\s*(?:\[([^\]]*)\])?").unwrap());
    static TEXT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\footnotetext\s*(?:\[([^\]]*)\])?\s*\{").unwrap());

    // Collect the note bodies first.
    let mut notes: HashMap<String, String> = HashMap::new();
    let mut removals = Vec::new();
    for caps in TEXT.captures_iter(body) {
        let whole = caps.get(0).unwrap();
        let open = whole.end() - 1;
        if let Some((content, end)) = extract_braced(body, open) {
            let key = caps
                .get(1)
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_else(|| notes.len().to_string());
            notes.insert(key, content);
            if removals
                .last()
                .is_none_or(|&(_, previous, _)| whole.start() >= previous)
            {
                removals.push((whole.start(), end, String::new()));
            }
        }
    }
    let out = super::apply_edits(body, removals);

    let mut index = 0usize;
    MARK.replace_all(&out, |caps: &regex::Captures| {
        let key = caps
            .get(1)
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_else(|| {
                let key = index.to_string();
                index += 1;
                key
            });
        match notes.get(&key) {
            Some(note) => format!("\\footnote{{{note}}}"),
            None => match caps.get(1) {
                Some(m) => format!("\\textsuperscript{{{}}}", m.as_str()),
                None => String::new(),
            },
        }
    })
    .into_owned()
}

// ---------------------------------------------------------------------------
// makecell
// ---------------------------------------------------------------------------

fn rewrite_makecell(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = find_first_of(rest, &["\\makecell", "\\thead"]) {
        let command = if rest[pos..].starts_with("\\makecell") {
            "\\makecell"
        } else {
            "\\thead"
        };
        out.push_str(&rest[..pos]);
        let mut cursor = pos + command.len();
        // Optional alignment argument.
        let skipped = skip_space(rest, cursor);
        if rest[skipped..].starts_with('[') {
            if let Some(close) = find_closing(rest, skipped, '[', ']') {
                cursor = close + 1;
            }
        }
        let skipped = skip_space(rest, cursor);
        if rest[skipped..].starts_with('{') {
            if let Some((content, end)) = extract_braced(rest, skipped) {
                out.push_str(&content.replace("\\\\", "\\newline "));
                rest = &rest[end..];
                continue;
            }
        }
        out.push_str(command);
        rest = &rest[cursor..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Simple replacements
// ---------------------------------------------------------------------------

fn rewrite_today(body: &str) -> String {
    body.replace(
        "\\today",
        "#datetime.today().display(\"[month repr:long] [day], [year]\")",
    )
}

fn rewrite_quotes(body: &str) -> String {
    body.replace("``", "\"").replace("''", "\"")
}

fn rewrite_checkmark(body: &str) -> String {
    body.replace("\\checkmark", "✓")
        .replace("\\textcheckmark", "✓")
}

// ---------------------------------------------------------------------------
// siunitx
// ---------------------------------------------------------------------------

fn rewrite_siunitx(body: &str, raw: &mut RawBlocks) -> String {
    let commands = [
        ("\\SIrange", 3),
        ("\\numrange", 2),
        ("\\SI", 2),
        ("\\qty", 2),
        ("\\si", 1),
        ("\\num", 1),
        ("\\ang", 1),
    ];
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    'outer: while !rest.is_empty() {
        for (command, arity) in commands {
            if let Some(after) = rest.strip_prefix(command) {
                if after.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    continue;
                }
                let mut cursor = command.len();
                if rest[cursor..].starts_with('*') {
                    cursor += 1;
                }
                let mut args = Vec::new();
                while args.len() < arity {
                    let skipped = skip_space(rest, cursor);
                    if rest[skipped..].starts_with('[') {
                        if let Some(close) = find_closing(rest, skipped, '[', ']') {
                            cursor = close + 1;
                            continue;
                        }
                    }
                    if rest[skipped..].starts_with('{') {
                        if let Some((content, end)) = extract_braced(rest, skipped) {
                            args.push(content);
                            cursor = end;
                            continue;
                        }
                    }
                    break;
                }
                let rendered = match (command, args.as_slice()) {
                    ("\\SI" | "\\qty", [value, unit]) => Some(format!(
                        "{}#h(0.167em){}",
                        format_number(value),
                        format_unit(unit)
                    )),
                    ("\\si", [unit]) => Some(format_unit(unit)),
                    ("\\num", [value]) => Some(format_number(value)),
                    ("\\ang", [value]) => Some(format!("{}°", value.trim())),
                    ("\\SIrange", [low, high, unit]) => Some(format!(
                        "{}–{}#h(0.167em){}",
                        format_number(low),
                        format_number(high),
                        format_unit(unit)
                    )),
                    ("\\numrange", [low, high]) => {
                        Some(format!("{}–{}", format_number(low), format_number(high)))
                    }
                    _ => None,
                };
                if let Some(rendered) = rendered {
                    out.push_str(&raw.push(rendered));
                    rest = &rest[cursor..];
                    continue 'outer;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn format_number(value: &str) -> String {
    let value = value.trim();
    let value = value.replace('-', "−");
    if let Some((mantissa, exponent)) = value.split_once(['e', 'E']) {
        let exponent = exponent.trim_start_matches('+');
        return format!("{} × 10{}", group_digits(mantissa), superscript(exponent));
    }
    group_digits(&value)
}

fn group_digits(value: &str) -> String {
    let (sign, rest) = match value.strip_prefix('−') {
        Some(rest) => ("−", rest),
        None => ("", value),
    };
    let (integer, fraction) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    if integer.len() <= 4 || !integer.chars().all(|c| c.is_ascii_digit()) {
        return value.to_string();
    }
    let mut grouped = String::new();
    for (index, ch) in integer.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.push('\u{202f}');
        }
        grouped.push(ch);
    }
    let grouped: String = grouped.chars().rev().collect();
    match fraction {
        Some(fraction) => format!("{sign}{grouped}.{fraction}"),
        None => format!("{sign}{grouped}"),
    }
}

fn superscript(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        out.push(match ch {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '-' | '−' => '⁻',
            '+' => '⁺',
            other => other,
        });
    }
    out
}

fn format_unit(unit: &str) -> String {
    let mut unit = unit.trim().to_string();
    unit = unit
        .replace("\\cdot", "·")
        .replace("\\times", "×")
        .replace("\\percent", "%")
        .replace("\\degree", "°")
        .replace("\\celsius", "°C")
        .replace("\\micro", "µ")
        .replace("\\ohm", "Ω")
        .replace("\\hertz", "Hz")
        .replace("\\metre", "m")
        .replace("\\meter", "m")
        .replace("\\second", "s")
        .replace("\\per", "/")
        .replace("\\squared", "²")
        .replace("\\angstrom", "Å")
        .replace("\\,", "")
        .replace("~", " ");
    // `kg.m/s^2` reads better as `kg·m/s²`.
    if unit.contains('.') && !unit.contains("..") {
        unit = unit.replace('.', "·");
    }
    unit = unit.replace("^-1", "⁻¹");
    unit = unit.replace("^{-1}", "⁻¹");
    unit = unit.replace("^2", "²");
    unit = unit.replace("^{2}", "²");
    unit = unit.replace("^3", "³");
    unit = unit.replace("^{3}", "³");
    unit
}

// ---------------------------------------------------------------------------
// Font Awesome
// ---------------------------------------------------------------------------

fn rewrite_fontawesome(body: &str, raw: &mut RawBlocks, warnings: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    let mut warned = false;

    while let Some(pos) = find_fa_command(rest) {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let (name, consumed) = if let Some(after) = tail.strip_prefix("\\faIcon") {
            let after_ws = after.trim_start();
            let ws = after.len() - after_ws.len();
            if after_ws.starts_with('{') {
                match extract_braced(after_ws, 0) {
                    Some((inner, end)) => (
                        inner.trim().trim_end_matches('*').to_string(),
                        "\\faIcon".len() + ws + end,
                    ),
                    None => {
                        out.push('\\');
                        rest = &tail[1..];
                        continue;
                    }
                }
            } else {
                out.push('\\');
                rest = &tail[1..];
                continue;
            }
        } else {
            let after = &tail[3..]; // skip `\fa`
            let mut word = String::new();
            for ch in after.chars() {
                if ch.is_ascii_alphanumeric() {
                    word.push(ch);
                } else {
                    break;
                }
            }
            let mut consumed = 3 + word.len();
            if tail[consumed..].starts_with('*') {
                consumed += 1;
            }
            (camel_to_kebab(&word), consumed)
        };

        match crate::fa_icons::lookup(&name) {
            Some((codepoint, style)) => {
                out.push_str(&raw.push(format!(
                    "#text(font: \"{}\", weight: \"{}\")[\\u{{{:x}}}]",
                    style.family(),
                    style.weight(),
                    codepoint
                )));
            }
            None => {
                if !warned {
                    warnings.push(format!(
                        "Font Awesome icon `{name}` is not in the embedded icon set and was dropped"
                    ));
                    warned = true;
                }
            }
        }
        // `consumed` is relative to `tail`, which starts at `pos`.
        rest = &rest[pos + consumed..];
    }
    out.push_str(rest);
    out
}

fn find_fa_command(src: &str) -> Option<usize> {
    let mut search = 0usize;
    while let Some(rel) = src[search..].find("\\fa") {
        let pos = search + rel;
        let after = &src[pos + 3..];
        if after.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Some(pos);
        }
        search = pos + 3;
    }
    None
}

fn camel_to_kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (index, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if index > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Citations and references
// ---------------------------------------------------------------------------

fn rewrite_cites(body: &str, warnings: &mut Vec<String>) -> String {
    // A real bibliography converts to Typst `figure(kind: "bib")` entries and
    // resolves to numbered citations; rewriting those keys to plain text would
    // throw that away.
    if body.contains("\\begin{thebibliography}")
        || body.contains("\\bibliography{")
        || body.contains("\\printbibliography")
    {
        return body.to_string();
    }

    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\\(?:cite|citep|citet|citealp|citeauthor|citeyear|parencite|textcite|autocite)\*?\s*(?:\[[^\]]*\]\s*){0,2}\{([^}]*)\}",
        )
        .unwrap()
    });
    let mut found = false;
    let out = RE
        .replace_all(body, |caps: &regex::Captures| {
            found = true;
            let keys = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let joined = keys
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .collect::<Vec<_>>()
                .join("; ");
            format!("[{joined}]")
        })
        .into_owned();
    if found {
        warnings.push(
            "citation keys were rendered as plain text because fast mode does not run BibTeX"
                .into(),
        );
    }
    out
}

fn rewrite_references(
    body: &str,
    theorem_labels: &HashMap<String, String>,
    warnings: &mut Vec<String>,
) -> String {
    static CREF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\(cref|Cref|autoref|namecref|labelcref)\s*\{([^}]*)\}").unwrap()
    });
    static THEOREM_REF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(?:ref|cref|Cref|autoref)\s*\{([^}]*)\}").unwrap());
    static PAGEREF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(?:pageref|vpageref)\s*\{([^}]*)\}").unwrap());
    static NAMEREF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\nameref\s*\{([^}]*)\}").unwrap());

    let mut out = body.to_string();

    // `\cref{a,b}` produces `@a,b` in `tylax`, which is not a valid reference.
    // Expand it into individual `\ref` commands so the converter handles each
    // label, and keep `tylax`'s "Table"/"Figure" word folding intact.
    out = CREF
        .replace_all(&out, |caps: &regex::Captures| {
            let labels = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let rendered: Vec<String> = labels
                .split(',')
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|label| {
                    theorem_labels
                        .get(label)
                        .cloned()
                        .unwrap_or_else(|| format!("\\ref{{{label}}}"))
                })
                .collect();
            if rendered.is_empty() {
                return String::new();
            }
            rendered.join(", ")
        })
        .into_owned();

    // Theorem references need the hand-numbered text; plain `\ref` is left to
    // the converter so it can fold the preceding "Table"/"Figure" word.
    out = THEOREM_REF
        .replace_all(&out, |caps: &regex::Captures| {
            let label = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            match theorem_labels.get(label) {
                Some(printed) => {
                    let number = printed
                        .rsplit_once(' ')
                        .map(|(_, n)| n.to_string())
                        .unwrap_or_else(|| printed.clone());
                    number
                }
                None => caps
                    .get(0)
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_default(),
            }
        })
        .into_owned();

    let mut warned_pageref = false;
    out = PAGEREF
        .replace_all(&out, |_caps: &regex::Captures| {
            if !warned_pageref {
                warnings.push(
                    "`\\pageref` is not supported in fast mode and was rendered as `??`".into(),
                );
                warned_pageref = true;
            }
            "??".to_string()
        })
        .into_owned();

    if NAMEREF.is_match(&out) {
        warnings.push("`\\nameref` renders the target number in fast mode, not its title".into());
        out = NAMEREF.replace_all(&out, r"\ref{${1}}").into_owned();
    }

    out
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

fn rewrite_color_groups(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = rest.find('{') {
        let group = &rest[pos + 1..];
        let inner = group.trim_start();
        if let Some(after) = inner.strip_prefix("\\color") {
            if let Some((name, end)) = take_group(after, 0) {
                if let Some((_, close)) = extract_braced(rest, pos) {
                    let start = pos + 1 + (group.len() - inner.len()) + "\\color".len() + end;
                    out.push_str(&rest[..pos]);
                    out.push_str(&format!(
                        "\\textcolor{{{name}}}{{{}}}",
                        rest[start..close - 1].trim_start()
                    ));
                    rest = &rest[close..];
                    continue;
                }
            }
        }
        out.push_str(&rest[..pos + 1]);
        rest = group;
    }
    out.push_str(rest);
    out
}

fn rewrite_colors(body: &str, style: &Style, warnings: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    let mut warned = std::collections::HashSet::new();

    while !rest.is_empty() {
        let mut matched = false;
        for (command, color_args) in [
            ("\\textcolor", 1usize),
            ("\\colorbox", 1),
            ("\\fcolorbox", 2),
            ("\\color", 1),
        ] {
            if !rest.starts_with(command) {
                continue;
            }
            let after = &rest[command.len()..];
            if after
                .chars()
                .next()
                .map(|c| c.is_ascii_alphabetic())
                .unwrap_or(false)
            {
                continue;
            }
            let mut cursor = command.len();
            let mut colors = Vec::new();
            let mut ok = true;
            for _ in 0..color_args {
                let skipped = skip_space(rest, cursor);
                if !rest[skipped..].starts_with('{') {
                    ok = false;
                    break;
                }
                match extract_braced(rest, skipped) {
                    Some((value, end)) => {
                        colors.push(value);
                        cursor = end;
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            out.push_str(command);
            for color in colors {
                out.push('{');
                match resolve_color(&color, style) {
                    Some(expr) => out.push_str(&expr),
                    None => {
                        let name = color.trim();
                        if warned.insert(name.to_string()) {
                            warnings.push(format!(
                                "colour `{name}` is not defined; it was rendered as black"
                            ));
                        }
                        out.push_str("rgb(\"#000000\")");
                    }
                }
                out.push('}');
            }
            rest = &rest[cursor..];
            matched = true;
            break;
        }
        if matched {
            continue;
        }
        if rest.starts_with("\\pagecolor") {
            // Page background changes are not part of the fast tier.
            let mut cursor = "\\pagecolor".len();
            let skipped = skip_space(rest, cursor);
            if rest[skipped..].starts_with('{') {
                if let Some((_, end)) = extract_braced(rest, skipped) {
                    cursor = end;
                }
            }
            warnings.push("`\\pagecolor` is not supported in fast mode and was ignored".into());
            rest = &rest[cursor..];
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn resolve_color(src: &str, style: &Style) -> Option<String> {
    let src = src.trim();
    if src.is_empty() {
        return None;
    }
    if let Some((_, value)) = style
        .colors
        .iter()
        .find(|(name, _)| name == src || name == &sanitize_ident(src))
    {
        return Some(value.clone());
    }
    if let Some(value) = parse_color_expression(src) {
        return Some(value);
    }
    // A `#RRGGBB` literal is not a named colour but is valid Typst.
    if let Some(hex) = src.strip_prefix('#') {
        if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(format!("rgb(\"#{}\")", hex.to_ascii_uppercase()));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Inline scripts and font families
// ---------------------------------------------------------------------------

fn rewrite_inline_scripts(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;

    while let Some(pos) = find_first_of(rest, &["\\textsuperscript", "\\textsubscript"]) {
        out.push_str(&rest[..pos]);
        let superscript = rest[pos..].starts_with("\\textsuperscript");
        let command = if superscript {
            "\\textsuperscript"
        } else {
            "\\textsubscript"
        };
        let after = &rest[pos + command.len()..];
        let skipped = skip_space(after, 0);
        let Some((content, end)) = extract_braced(after, skipped) else {
            out.push_str(&rest[..pos + command.len()]);
            rest = after;
            continue;
        };
        let open = if superscript {
            "#text(size: 0.7em, baseline: 0.35em)["
        } else {
            "#text(size: 0.7em, baseline: -0.2em)["
        };
        let (open_marker, close_marker) = raw.push_container(open, "]");
        out.push_str(&open_marker);
        out.push_str(&content);
        out.push_str(&close_marker);
        rest = &after[end..];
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

fn rewrite_text_family(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = body.to_string();

    // Commands with a braced argument.
    for (command, open, close) in [
        ("\\textsc", "#smallcaps[", "]"),
        ("\\sout", "#strike[", "]"),
        ("\\hl", "#highlight[", "]"),
        ("\\textsf", "#text(font: \"Inter\")[", "]"),
        ("\\textrm", "#text(font: \"New Computer Modern\")[", "]"),
        (
            "\\textnormal",
            "#text(style: \"normal\", weight: \"regular\")[",
            "]",
        ),
    ] {
        out = wrap_command_groups(&out, command, open, close, raw);
    }

    // Declaration groups: `{\sffamily ...}` and friends.
    for (declaration, open, close) in [
        ("\\sffamily", "#text(font: \"Inter\")[", "]"),
        ("\\rmfamily", "#text(font: \"New Computer Modern\")[", "]"),
        (
            "\\ttfamily",
            "#text(font: \"New Computer Modern Mono\")[",
            "]",
        ),
        ("\\bfseries", "#text(weight: \"bold\")[", "]"),
        ("\\mdseries", "#text(weight: \"regular\")[", "]"),
        ("\\itshape", "#text(style: \"italic\")[", "]"),
        ("\\scshape", "#smallcaps[", "]"),
    ] {
        out = wrap_declaration_groups(&out, declaration, open, close, raw);
    }
    out
}

fn wrap_command_groups(
    body: &str,
    command: &str,
    open: &str,
    close: &str,
    raw: &mut RawBlocks,
) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = rest.find(command) {
        let after = &rest[pos + command.len()..];
        if after
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic())
            .unwrap_or(false)
        {
            out.push_str(&rest[..pos + command.len()]);
            rest = after;
            continue;
        }
        let skipped = skip_space(after, 0);
        let Some((_content, end)) = extract_braced(after, skipped) else {
            out.push_str(&rest[..pos + command.len()]);
            rest = after;
            continue;
        };
        out.push_str(&rest[..pos]);
        let (open_marker, close_marker) = raw.push_container(open, close);
        out.push_str(&open_marker);
        out.push_str(&after[skipped + 1..end - 1]);
        out.push_str(&close_marker);
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn wrap_declaration_groups(
    body: &str,
    declaration: &str,
    open: &str,
    close: &str,
    raw: &mut RawBlocks,
) -> String {
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    let bytes = body.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let inner = &body[i + 1..];
            let trimmed = inner.trim_start();
            if let Some(after) = trimmed.strip_prefix(declaration) {
                if after
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphabetic())
                    .unwrap_or(false)
                {
                    let ch = body[i..].chars().next().unwrap();
                    out.push(ch);
                    i += ch.len_utf8();
                    continue;
                }
                if let Some((_content, group_end)) = extract_braced(body, i) {
                    let content_start = i + 1 + (inner.len() - trimmed.len()) + declaration.len();
                    let (open_marker, close_marker) = raw.push_container(open, close);
                    out.push_str(&open_marker);
                    out.push_str(&body[content_start..group_end - 1]);
                    out.push_str(&close_marker);
                    i = group_end;
                    continue;
                }
            }
        }
        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

fn rewrite_lists(
    body: &str,
    style: &Style,
    raw: &mut RawBlocks,
    warnings: &mut Vec<String>,
) -> (String, Vec<ListSpec>) {
    let mut specs = Vec::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    let mut cursor = 0usize;
    while let Some(pos) = body[cursor..].find("\\begin{") {
        let start = cursor + pos;
        let Some((env, after_env)) = take_group(body, start + "\\begin{".len() - 1) else {
            cursor = start + 1;
            continue;
        };
        let kind = match env.trim() {
            "itemize" => ListKind::Itemize,
            "enumerate" => ListKind::Enumerate,
            "description" => ListKind::Description,
            _ => {
                cursor = after_env;
                continue;
            }
        };
        let Some((content_end, end_end)) = find_environment_end(body, after_env, env.trim()) else {
            cursor = after_env;
            continue;
        };
        let content = &body[after_env..content_end];
        let (options, content_start) = read_optional_group(content);
        let mut spec = ListSpec {
            kind,
            numbering: None,
            marker: None,
            indent: None,
            body_indent: None,
            spacing: None,
            start: None,
        };
        if let Some(options) = options.filter(|_| style.enumitem) {
            apply_list_options(&options, &mut spec);
        }

        // A uniform `\item[label]` becomes the list marker instead of being
        // duplicated on every item. Only do this for flat lists.
        if kind == ListKind::Itemize && !content.contains("\\begin{itemize}") {
            if let Some(first) = uniform_item_label(&content[content_start..]) {
                match item_marker(&first) {
                    Some(marker) => {
                        spec.marker = Some(marker);
                        for (label_start, label_end) in
                            find_item_label_ranges(&content[content_start..])
                        {
                            edits.push((
                                after_env + content_start + label_start,
                                after_env + content_start + label_end,
                                String::new(),
                            ));
                        }
                    }
                    None => warnings.push(format!(
                        "item label `{first}` could not be mapped to a Typst marker; it was left in the item text"
                    )),
                }
            }
        }

        // Scope the `#set` rule to the list so sibling lists are unaffected.
        if let Some(rule) = list_set_rule(&spec) {
            // A newline keeps the `#set` rule from running into the first
            // list item on the same line, which Typst reads as one expression.
            let (open, close) = raw.push_container(format!("#[\n{rule}\n"), "]");
            edits.push((start, start, open));
            edits.push((end_end, end_end, close));
        }

        specs.push(spec);
        cursor = end_end;
    }

    (super::apply_edits(body, edits), specs)
}

/// Return the label if every top-level `\item` in `content` carries the same one.
fn uniform_item_label(content: &str) -> Option<String> {
    let labels: Vec<String> = find_item_label_ranges(content)
        .into_iter()
        .map(|(start, end)| content[start + 1..end - 1].trim().to_string())
        .collect();
    let first = labels.first()?;
    labels
        .iter()
        .all(|label| label == first)
        .then(|| first.clone())
}

/// Build the scoped `#set` rule that reproduces an `enumitem` configuration.
fn list_set_rule(spec: &ListSpec) -> Option<String> {
    let mut params = Vec::new();
    match spec.kind {
        ListKind::Enumerate => {
            if let Some(numbering) = &spec.numbering {
                params.push(format!("numbering: \"{}\"", numbering.replace('"', "\\\"")));
            }
            if let Some(start) = spec.start {
                params.push(format!("start: {start}"));
            }
        }
        ListKind::Itemize => {
            if let Some(marker) = &spec.marker {
                if marker.is_empty() {
                    // A per-level array: suppress only the current level so
                    // nested lists keep LaTeX's default markers.
                    params.push("marker: ([], [--], [\\*])".into());
                } else {
                    params.push(format!("marker: ([{marker}], [--], [\\*])"));
                }
            }
        }
        ListKind::Description => {}
    }
    if let Some(indent) = &spec.indent {
        params.push(format!("indent: {indent}"));
    }
    if let Some(body_indent) = &spec.body_indent {
        params.push(format!("body-indent: {body_indent}"));
    }
    if let Some(spacing) = &spec.spacing {
        params.push(format!("spacing: {spacing}"));
    }
    if params.is_empty() {
        return None;
    }
    let function = match spec.kind {
        ListKind::Enumerate => "enum",
        ListKind::Itemize => "list",
        ListKind::Description => return None,
    };
    Some(format!("#set {function}({})", params.join(", ")))
}

/// Find `\end{env}` matching the opening at `from`, honouring nesting.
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

fn read_optional_group(src: &str) -> (Option<String>, usize) {
    let skipped = skip_space(src, 0);
    if src[skipped..].starts_with('[') {
        if let Some(close) = find_closing(src, skipped, '[', ']') {
            return (Some(src[skipped + 1..close].to_string()), close + 1);
        }
    }
    (None, 0)
}

fn apply_list_options(options: &str, spec: &mut ListSpec) {
    for raw in options.split(',') {
        let option = raw.trim();
        if option.is_empty() {
            continue;
        }
        let (key, value) = option
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .unwrap_or((option, ""));
        match key {
            "label" => {
                // An explicit empty label means "no marker at all", which
                // resume templates use to hang entry headings on a list.
                if value.trim() == "{}" || value.trim() == "\u{0}" || value.is_empty() {
                    spec.marker = Some(String::new());
                } else if spec.kind == ListKind::Enumerate {
                    if let Some(numbering) = enum_numbering(value) {
                        spec.numbering = Some(numbering);
                    }
                } else if let Some(marker) = item_marker(value) {
                    spec.marker = Some(marker);
                }
            }
            "leftmargin" => {
                spec.indent = Some(if value == "*" {
                    "0pt".into()
                } else if is_typst_length(value) {
                    value.to_string()
                } else {
                    "1.2em".into()
                });
            }
            "labelindent" | "labelsep" => {
                if is_typst_length(value) {
                    spec.body_indent = Some(value.to_string());
                }
            }
            "itemsep" | "parsep" | "topsep" => {
                if value == "0pt" || value == "0ex" {
                    spec.spacing = Some("0.1em".into());
                } else if is_typst_length(value) {
                    spec.spacing = Some(value.to_string());
                }
            }
            "noitemsep" | "nosep" => spec.spacing = Some("0.1em".into()),
            "start" => {
                if let Ok(start) = value.parse::<u32>() {
                    spec.start = Some(start);
                }
            }
            "begin" => {
                if let Ok(start) = value.parse::<u32>() {
                    spec.start = Some(start);
                }
            }
            _ => {}
        }
    }
}

/// Translate an `enumitem` label such as `(\alph*)` into a Typst pattern.
fn enum_numbering(label: &str) -> Option<String> {
    let label = label.trim();
    let label = label
        .strip_prefix('$')
        .and_then(|l| l.strip_suffix('$'))
        .unwrap_or(label);
    let token = ["\\alph*", "\\Alph*", "\\roman*", "\\Roman*", "\\arabic*"]
        .into_iter()
        .find(|t| label.contains(t))?;
    let pattern = match token {
        "\\alph*" => "a",
        "\\Alph*" => "A",
        "\\roman*" => "i",
        "\\Roman*" => "I",
        _ => "1",
    };
    let before = &label[..label.find(token).unwrap()];
    let after = &label[label.find(token).unwrap() + token.len()..];
    let before = latex_literal(before)?;
    let after = latex_literal(after)?;
    Some(format!("{before}{pattern}{after}"))
}

fn latex_literal(src: &str) -> Option<String> {
    let mut out = String::new();
    for ch in src.chars() {
        match ch {
            '(' | ')' | '[' | ']' | '.' | ':' | '-' | '–' | '—' | '*' => out.push(ch),
            ' ' => {}
            '\\' => return None,
            _ => out.push(ch),
        }
    }
    Some(out)
}

fn item_marker(label: &str) -> Option<String> {
    let label = label.trim();
    let label = label
        .strip_prefix('$')
        .and_then(|l| l.strip_suffix('$'))
        .unwrap_or(label)
        .trim();
    let marker = match label {
        "\\textbullet" | "\\bullet" | "•" => "•".to_string(),
        "--" | "–" | "\\textendash" | "\\endash" => "–".to_string(),
        "---" | "—" | "\\textemdash" | "\\emdash" => "—".to_string(),
        "*" | "\\ast" | "\\textasteriskcentered" => "*".to_string(),
        "\\star" | "\\bigstar" => "$star$".to_string(),
        "\\diamond" | "\\Diamond" => "$diamond$".to_string(),
        "\\triangleright" | "\\blacktriangleright" => "$triangle.stroked.r$".to_string(),
        "\\checkmark" => "✓".to_string(),
        ">" | "\\textgreater" => "›".to_string(),
        "\\rightarrow" | "\\to" => "→".to_string(),
        "\\Rightarrow" => "⇒".to_string(),
        other if !other.contains('\\') && !other.contains('{') && !other.contains('}') => {
            other.to_string()
        }
        _ => return None,
    };
    Some(marker)
}

/// Byte ranges of `[label]` in top-level `\item[label]` commands.
fn find_item_label_ranges(content: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cursor = 0usize;
    while let Some(pos) = content[cursor..].find("\\item") {
        let start = cursor + pos;
        let after = &content[start + "\\item".len()..];
        if after
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic())
            .unwrap_or(false)
        {
            cursor = start + "\\item".len();
            continue;
        }
        let skipped = skip_space(after, 0);
        if after[skipped..].starts_with('[') {
            if let Some(close) = find_closing(after, skipped, '[', ']') {
                let abs = start + "\\item".len();
                ranges.push((abs + skipped, abs + close + 1));
                cursor = abs + close + 1;
                continue;
            }
        }
        cursor = start + "\\item".len();
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preprocessor::preamble::Style;

    fn rewrite_body(body: &str) -> String {
        let mut raw = RawBlocks::default();
        let mut warnings = Vec::new();
        let (out, _) = rewrite(
            body,
            &Style::default(),
            &HashMap::new(),
            &mut raw,
            &mut warnings,
        );
        raw.expand(&out)
    }

    #[test]
    fn linebreak_spacing_becomes_vertical_space() {
        assert!(rewrite_body("A\\\\[5pt]B").contains("\\vspace{5pt}"));
    }

    #[test]
    fn siunitx_is_rendered_without_math_text() {
        let out = rewrite_body("\\SI{9.81}{m/s^2}");
        assert!(out.contains("9.81"));
        assert!(out.contains("m/s²"));
        assert!(!out.contains("space"));
    }

    #[test]
    fn cites_become_bracketed_text() {
        let mut raw = RawBlocks::default();
        let mut warnings = Vec::new();
        let (out, _) = rewrite(
            "See \\cite{a,b}.",
            &Style::default(),
            &HashMap::new(),
            &mut raw,
            &mut warnings,
        );
        assert!(out.contains("[a; b]"));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn enum_label_maps_to_typst_pattern() {
        assert_eq!(enum_numbering("(\\alph*)").as_deref(), Some("(a)"));
        assert_eq!(enum_numbering("\\Roman*.").as_deref(), Some("I."));
    }

    #[test]
    fn uniform_item_label_becomes_marker() {
        let mut raw = RawBlocks::default();
        let mut warnings = Vec::new();
        let (out, specs) = rewrite(
            "\\begin{itemize}\\item[--] A\\item[--] B\\end{itemize}",
            &Style::default(),
            &HashMap::new(),
            &mut raw,
            &mut warnings,
        );
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].marker.as_deref(), Some("–"));
        assert!(raw
            .expand(&out)
            .contains("\\begin{itemize}\\item A\\item B\\end{itemize}"));
        assert!(raw.expand(&out).contains("#set list(marker: ([–]"));
    }
}
