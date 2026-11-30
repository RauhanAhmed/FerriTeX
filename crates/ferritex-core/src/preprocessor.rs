//! Stage 1: deterministic LaTeX pre-processing.
//!
//! Everything here is pure string manipulation: no filesystem, no network, no
//! subprocesses. The output is a [`PreparedDocument`] that the converter turns
//! into Typst and finally PDF bytes.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::error::{FerriError, Result};

mod body;
mod containers;
mod preamble;
mod table;
pub(crate) use preamble::parse_color_expression;

pub use body::ListSpec;
pub use preamble::{FontFamily, HeadingFormat, ListStyle, ParStyle, Style, TableSpec};
pub(crate) use table::apply_specs as apply_table_specs;

/// Built-in Tier-1 class shims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shim {
    /// `article`, `report`, `book`, and close relatives.
    Classic,
    /// Jake Gutierrez's resume template.
    JakeResume,
    /// IEEEtran conference/journal layout.
    Ieee,
}

impl Shim {
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::JakeResume => "jakes_resume",
            Self::Ieee => "ieee",
        }
    }
}

/// Page margins as Typst-compatible length strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Margins {
    pub top: String,
    pub bottom: String,
    pub left: String,
    pub right: String,
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            top: "1in".into(),
            bottom: "1in".into(),
            left: "1in".into(),
            right: "1in".into(),
        }
    }
}

/// A document that passed pre-processing and is ready for AST conversion.
#[derive(Debug, Clone)]
pub struct PreparedDocument {
    /// LaTeX body with macros prepended and compatibility rewrites applied.
    pub body: String,
    /// Selected class shim.
    pub shim: Shim,
    /// Typst paper name (`a4`, `us-letter`, ...).
    pub paper: String,
    /// Base font size in points.
    pub font_size: f64,
    /// Resolved margins.
    pub margins: Margins,
    /// Whether the class asked for two columns.
    pub two_column: bool,
    /// Parsed `\title{...}`.
    pub title: Option<String>,
    /// Parsed `\author{...}`.
    pub author: Option<String>,
    /// Parsed `\date{...}`.
    pub date: Option<String>,
    /// Whether the source contained `\maketitle`.
    pub maketitle: bool,
    /// Whether `hyperref` was loaded.
    pub hyperref: bool,
    /// Non-fatal conversion notes.
    pub warnings: Vec<String>,
    /// Raw Typst snippets keyed by placeholder index.
    pub raw_blocks: Vec<String>,
    /// Opening Typst syntax for container environments, keyed by sentinel index.
    pub raw_open: Vec<String>,
    /// Closing Typst syntax for container environments, keyed by sentinel index.
    pub raw_close: Vec<String>,
    /// The resolved asset map (normalised keys).
    pub assets: HashMap<String, Vec<u8>>,
    /// `\definecolor` / `\colorlet` declarations, as Typst `let` bindings.
    pub colors: Vec<(String, String)>,
    /// Per-level `\titleformat` overrides. Index 0 is `\section`.
    pub heading_styles: Vec<Option<HeadingFormat>>,
    /// Typst page numbering pattern, or `"none"`.
    pub page_numbering: Option<String>,
    /// Typst expression for the running header, if any.
    pub page_header: Option<String>,
    /// Typst expression for the running footer, if any.
    pub page_footer: Option<String>,
    /// Stroke width for the rule under a `fancyhdr` header.
    pub headrule: Option<String>,
    /// Paragraph-level typography.
    pub par: ParStyle,
    /// Default list geometry.
    pub list: ListStyle,
    /// Base family selected by the preamble.
    pub font_family: FontFamily,
    /// Proportional cell inset derived from `\arraystretch`.
    pub table_inset: Option<String>,
    /// `\newtheorem` declarations: `(environment, printed label)`.
    pub theorems: Vec<(String, String)>,
    /// Table geometry in source order, paired with generated Typst tables.
    pub table_specs: Vec<TableSpec>,
    /// List options in source order, paired with generated Typst lists.
    pub list_specs: Vec<ListSpec>,
}

impl PreparedDocument {
    /// Replace raw Typst placeholders and container sentinels in one pass.
    pub fn expand_raw_blocks(&self, typst: &str) -> String {
        expand_tokens(typst, &self.raw_blocks, &self.raw_open, &self.raw_close)
    }
}

/// Marker prefix for inline raw Typst placeholders.
const BLOCK_MARK: &str = "ZZFERRITEXBLOCKZZ";
/// Marker prefix that opens a container environment.
const OPEN_MARK: &str = "ZZFERRITEXOPEN";
/// Marker prefix that closes a container environment.
const CLOSE_MARK: &str = "ZZFERRITEXCLOSE";
/// Every marker ends with this suffix after its decimal index.
const MARK_SUFFIX: &str = "ZZ";

fn placeholder(index: usize) -> String {
    format!("{BLOCK_MARK}{index}{MARK_SUFFIX}")
}

fn open_token(index: usize) -> String {
    format!("{OPEN_MARK}{index}{MARK_SUFFIX}")
}

fn close_token(index: usize) -> String {
    format!("{CLOSE_MARK}{index}{MARK_SUFFIX}")
}

/// Apply non-overlapping source edits without shifting the remaining input for each edit.
fn apply_edits(source: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    edits.sort_by_key(|&(start, end, _)| (start, end));
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0;
    for (start, end, replacement) in edits {
        debug_assert!(cursor <= start, "overlapping source edits");
        if start < cursor {
            continue;
        }
        out.push_str(&source[cursor..start]);
        out.push_str(&replacement);
        cursor = end;
    }
    out.push_str(&source[cursor..]);
    out
}

/// A sink for raw Typst that must survive LaTeX → Typst conversion untouched.
#[derive(Default)]
pub(crate) struct RawBlocks {
    inline: Vec<String>,
    open: Vec<String>,
    close: Vec<String>,
}

impl RawBlocks {
    /// Expand every marker in `typst`, used by unit tests.
    #[cfg(test)]
    pub(crate) fn expand(&self, typst: &str) -> String {
        expand_tokens(typst, &self.inline, &self.open, &self.close)
    }

    pub(crate) fn push(&mut self, typst: impl Into<String>) -> String {
        let index = self.inline.len();
        self.inline.push(typst.into());
        placeholder(index)
    }

    /// Register a container pair and return its `(open, close)` markers.
    ///
    /// The inner LaTeX stays in place, so it still goes through the converter
    /// exactly once; only the environment boundaries become raw Typst.
    pub(crate) fn push_container(
        &mut self,
        open: impl Into<String>,
        close: impl Into<String>,
    ) -> (String, String) {
        let index = self.open.len();
        self.open.push(open.into());
        self.close.push(close.into());
        (open_token(index), close_token(index))
    }
}

/// Expand every marker in a single left-to-right scan.
fn expand_tokens(typst: &str, inline: &[String], open: &[String], close: &[String]) -> String {
    let mut out = String::with_capacity(typst.len() + inline.len() * 24);
    let mut rest = typst;
    while let Some(start) = rest.find("ZZFERRITEX") {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let mut replaced = false;
        for (mark, table) in [(BLOCK_MARK, inline), (OPEN_MARK, open), (CLOSE_MARK, close)] {
            if let Some(after) = tail.strip_prefix(mark) {
                if let Some(end) = after.find(MARK_SUFFIX) {
                    if let Ok(index) = after[..end].parse::<usize>() {
                        if let Some(value) = table.get(index) {
                            out.push_str(value);
                            rest = &after[end + MARK_SUFFIX.len()..];
                            replaced = true;
                            break;
                        }
                    }
                }
            }
        }
        if !replaced {
            // Not one of ours: emit the first byte and keep scanning.
            let ch = tail.chars().next().unwrap();
            out.push(ch);
            rest = &tail[ch.len_utf8()..];
        }
    }
    out.push_str(rest);
    out
}

/// Pre-process `latex` into a [`PreparedDocument`].
pub fn preprocess(
    latex: &str,
    assets: &HashMap<String, Vec<u8>>,
    margin_override: Option<&str>,
    font_size_override: Option<&str>,
) -> Result<PreparedDocument> {
    let mut warnings = Vec::new();

    if latex.trim().is_empty() {
        return Err(FerriError::syntax("LaTeX input is empty"));
    }
    if latex.len() > 8 * 1024 * 1024 {
        return Err(FerriError::syntax(
            "LaTeX input exceeds the 8 MiB safety limit",
        ));
    }

    // Null bytes are legal in a Rust/Python string but never meaningful in
    // LaTeX. Replace them so the lexer cannot be confused.
    let latex = if latex.contains('\0') {
        warnings.push("replaced NUL bytes in the input with spaces".into());
        latex.replace('\0', " ")
    } else {
        latex.to_string()
    };

    // Normalise line endings early so line numbers are stable.
    let latex = latex.replace("\r\n", "\n").replace('\r', "\n");

    let assets = normalise_assets(assets)?;

    // Strip comments *before* locating document boundaries: comment removal
    // shortens the string, so offsets computed on the raw source would not be
    // valid for the stripped text (and could even be out of bounds).
    let mut raw = RawBlocks::default();
    let protected =
        if latex.contains("\\lst") || latex.contains("\\verb") || latex.contains("{lstlisting}") {
            containers::rewrite_verbatim(&latex, &mut raw)
        } else {
            latex
        };
    let stripped = strip_comments(&protected);

    // ---- document boundaries -------------------------------------------------
    let (begin, body_start) = find_begin_document(&stripped).ok_or_else(|| {
        FerriError::syntax_at(
            "missing \\begin{document}. FerriTeX v0.1 does not support fragment mode.",
            1,
            1,
            first_line(&stripped),
        )
    })?;
    let (body_end, _) = find_end_document(&stripped).ok_or_else(|| {
        let (line, column) = line_col(&stripped, begin);
        FerriError::syntax_at(
            "found \\begin{document} but no matching \\end{document}",
            line,
            column,
            line_text(&stripped, line),
        )
    })?;
    if body_end < body_start {
        let (line, column) = line_col(&stripped, begin);
        return Err(FerriError::syntax_at(
            "\\end{document} appears before \\begin{document}",
            line,
            column,
            line_text(&stripped, line),
        ));
    }

    let preamble = stripped[..begin].to_string();
    let raw_body = stripped[body_start..body_end].to_string();

    // ---- unsupported primitives ---------------------------------------------
    scan_unsupported(&stripped)?;

    // ---- packages and layout declarations ------------------------------------
    let mut style = preamble::parse_style(&stripped, &mut warnings)?;

    // ---- class and options ---------------------------------------------------
    let (class, class_options) = parse_document_class(&preamble);
    let shim = resolve_shim(&class, &assets)?;

    let mut paper = default_paper(shim);
    let mut font_size = default_font_size(shim);
    let mut two_column = matches!(shim, Shim::Ieee);

    for option in &class_options {
        let option = option.trim();
        match option {
            "a4paper" => paper = "a4".into(),
            "letterpaper" => paper = "us-letter".into(),
            "legalpaper" => paper = "us-legal".into(),
            "a5paper" => paper = "a5".into(),
            "10pt" => font_size = 10.0,
            "11pt" => font_size = 11.0,
            "12pt" => font_size = 12.0,
            "twocolumn" => two_column = true,
            // IEEEtran layout modes and the generic presentation options do
            // not change the rendered result in this engine.
            "conference" | "journal" | "technote" | "peerreview" | "peerreviewca" => {}
            "" | "onecolumn" | "oneside" | "twoside" | "draft" | "final" | "openany"
            | "openright" | "titlepage" | "notitlepage" | "leqno" | "fleqn" | "landscape" => {}
            other => {
                if other.ends_with("pt") {
                    // Unknown point size: ignore rather than fail.
                } else {
                    warnings.push(format!("ignored document class option `{other}`"));
                }
            }
        }
    }

    // ---- packages ------------------------------------------------------------
    let mut margins = default_margins(shim);
    let mut hyperref = false;

    for (options, names, offset) in parse_usepackage(&preamble) {
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            match name {
                "geometry" => {
                    apply_geometry(
                        &options,
                        &mut margins,
                        &mut paper,
                        &mut two_column,
                        &mut warnings,
                        &preamble,
                        offset,
                    );
                }
                "hyperref" => hyperref = true,
                _ => {}
            }
        }
    }

    // ---- metadata ------------------------------------------------------------
    let title = command_arg(&preamble, "title").map(|(s, _)| clean_metadata(&s, shim));
    let author = command_arg(&preamble, "author").map(|(s, _)| clean_metadata(&s, shim));
    let mut date = command_arg(&preamble, "date").map(|(s, _)| clean_metadata(&s, shim));
    if shim == Shim::Ieee && date.is_none() {
        // IEEEtran suppresses \today by default when \date{} is absent.
        date = Some(String::new());
    }
    let maketitle = contains_command(&raw_body, "maketitle");

    // ---- macros from the preamble and local class files ----------------------
    let mut macro_defs = extract_macros(&preamble);
    if let Some(bytes) = find_class_file(&class, &assets) {
        match std::str::from_utf8(bytes) {
            Ok(cls_source) => {
                let cls_source = strip_comments(cls_source);
                macro_defs.extend(extract_macros(&cls_source));
            }
            Err(_) => warnings.push(format!(
                "local class file `{class}.cls` is not valid UTF-8; macros were not inlined"
            )),
        }
    }
    check_macro_recursion(&macro_defs)?;

    // ---- body rewrites -------------------------------------------------------
    let body = inline_inputs(&raw_body, &assets, 0)?;
    let mut body = body;

    // Remove structural commands that FerriTeX assembles itself.
    body = remove_command(&body, "maketitle");
    let outline = raw.push("#outline(title: \"Contents\", depth: 2)");
    body = body.replace("\\tableofcontents", &outline);
    body = remove_command(&body, "bibliographystyle");

    // Macro definitions must be visible to the converter, and their bodies need
    // the same compatibility rewrites as the document body.
    let mut combined = if macro_defs.is_empty() {
        body
    } else {
        format!("{}\n{}", macro_defs.join("\n"), body)
    };

    combined = replace_hfill(&combined);
    combined = rewrite_spaced_tabular(&combined);
    if shim == Shim::Ieee {
        combined = rewrite_ieee_blocks(combined, &mut raw);
    }

    let (combined, theorem_labels) =
        containers::rewrite(&combined, &style, &mut raw, &mut warnings)?;
    let (combined, list_specs) =
        body::rewrite(&combined, &style, &theorem_labels, &mut raw, &mut warnings);
    let (combined, table_specs) = table::rewrite(&combined, &style, &mut warnings);
    let combined = rewrite_rules(&combined, &mut raw);
    let combined = resolve_includegraphics(&combined, &assets)?;

    // Validate the LaTeX we are about to convert.
    validate_braces(&combined)?;
    validate_environments(&combined)?;
    validate_math_delimiters(&combined)?;
    validate_left_right(&combined)?;

    // Overrides from the Python API win over the preamble.
    if let Some(size) = font_size_override {
        let size = size.trim();
        let parsed = size.trim_end_matches("pt").parse::<f64>().map_err(|_| {
            FerriError::syntax(format!(
                "invalid font_size `{size}`; expected a value like \"11pt\""
            ))
        })?;
        if !(5.0..=30.0).contains(&parsed) {
            return Err(FerriError::syntax(format!(
                "font_size `{size}` is outside the supported 5pt–30pt range"
            )));
        }
        font_size = parsed;
    }

    if let Some(margin) = margin_override {
        let margin = margin.trim();
        if margin.is_empty() {
            return Err(FerriError::syntax("margin must not be empty"));
        }
        if !is_length(margin) {
            return Err(FerriError::syntax(format!(
                "invalid margin `{margin}`; expected a length such as \"1in\" or \"2.5cm\""
            )));
        }
        margins = Margins {
            top: margin.into(),
            bottom: margin.into(),
            left: margin.into(),
            right: margin.into(),
        };
    }

    Ok(PreparedDocument {
        body: combined,
        shim,
        paper,
        font_size,
        margins,
        two_column,
        title,
        author,
        date,
        maketitle,
        hyperref,
        warnings,
        raw_blocks: raw.inline,
        raw_open: raw.open,
        raw_close: raw.close,
        assets,
        colors: style.colors,
        heading_styles: {
            for heading in style.headings.iter_mut().flatten() {
                heading.size = heading.size.map(|scale| scale * font_size);
            }
            style.headings
        },
        page_numbering: style.numbering,
        page_header: style.header,
        page_footer: style.footer,
        headrule: style.headrule,
        par: style.par,
        list: style.list,
        font_family: style.family,
        table_inset: style.table_inset,
        theorems: style.theorems,
        table_specs,
        list_specs,
    })
}

// ---------------------------------------------------------------------------
// Asset handling
// ---------------------------------------------------------------------------

/// Validate and normalise asset keys.
pub fn normalise_assets(assets: &HashMap<String, Vec<u8>>) -> Result<HashMap<String, Vec<u8>>> {
    let mut out = HashMap::with_capacity(assets.len());
    for (key, data) in assets {
        let normalised = normalise_asset_path(key)?;
        if out.insert(normalised.clone(), data.clone()).is_some() {
            return Err(FerriError::compilation(
                "asset paths collide after normalization",
                format!("multiple asset keys resolve to `{normalised}`"),
            ));
        }
    }
    Ok(out)
}

/// Reject traversal and absolute paths, then normalise `./` prefixes.
pub fn normalise_asset_path(path: &str) -> Result<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(FerriError::asset_not_found(path));
    }
    if trimmed.contains('\0') {
        return Err(FerriError::asset_not_found(path));
    }
    let unified = trimmed.replace('\\', "/");
    if unified.starts_with('/') || unified.starts_with("~/") || unified.contains(':') {
        return Err(FerriError::asset_not_found(path));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in unified.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                return Err(FerriError::asset_not_found(path));
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Err(FerriError::asset_not_found(path));
    }
    Ok(parts.join("/"))
}

fn resolve_asset(name: &str, assets: &HashMap<String, Vec<u8>>) -> Option<String> {
    let name = name.trim().trim_matches('"').trim();
    if name.is_empty() {
        return None;
    }
    let name = normalise_asset_path(name).ok()?;
    if assets.contains_key(&name) {
        return Some(name);
    }
    let has_extension = std::path::Path::new(&name)
        .extension()
        .map(|e| !e.is_empty())
        .unwrap_or(false);
    if !has_extension {
        for ext in ["png", "jpg", "jpeg", "svg", "pdf", "gif", "webp"] {
            let candidate = format!("{name}.{ext}");
            if assets.contains_key(&candidate) {
                return Some(candidate);
            }
        }
    }
    // Fall back to a unique basename match. This mirrors `\graphicspath`.
    let base = std::path::Path::new(&name).file_name()?.to_str()?;
    let base_stem = std::path::Path::new(base)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(base);
    let mut matches: Vec<&String> = assets
        .keys()
        .filter(|key| {
            let file_name = std::path::Path::new(key)
                .file_name()
                .and_then(|f| f.to_str())
                .unwrap_or("");
            let stem = std::path::Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name);
            file_name == base || stem == base_stem
        })
        .collect();
    if matches.len() == 1 {
        return Some(matches.remove(0).clone());
    }
    None
}

fn find_class_file<'a>(class: &str, assets: &'a HashMap<String, Vec<u8>>) -> Option<&'a Vec<u8>> {
    let candidates = [
        format!("{class}.cls"),
        format!("{}.cls", class.to_ascii_lowercase()),
        format!("classes/{class}.cls"),
    ];
    candidates.iter().find_map(|c| assets.get(c))
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn find_begin_document(src: &str) -> Option<(usize, usize)> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\begin\s*\{\s*document\s*\}").unwrap());
    RE.find(src).map(|m| (m.start(), m.end()))
}

fn find_end_document(src: &str) -> Option<(usize, usize)> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\end\s*\{\s*document\s*\}").unwrap());
    RE.find_iter(src).last().map(|m| (m.start(), m.end()))
}

fn parse_document_class(preamble: &str) -> (String, Vec<String>) {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\documentclass\s*(?:\[([^\]]*)\])?\s*\{\s*([^}]*?)\s*\}").unwrap()
    });
    if let Some(caps) = RE.captures(preamble) {
        let options = caps
            .get(1)
            .map(|m| {
                m.as_str()
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let class = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("article");
        let class = class
            .trim_end_matches(".cls")
            .rsplit('/')
            .next()
            .unwrap_or(class)
            .to_string();
        (class, options)
    } else {
        ("article".into(), Vec::new())
    }
}

pub(crate) fn parse_usepackage(preamble: &str) -> Vec<(String, String, usize)> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\usepackage\s*(?:\[([^\]]*)\])?\s*\{\s*([^}]*?)\s*\}").unwrap()
    });
    RE.captures_iter(preamble)
        .map(|caps| {
            let options = caps
                .get(1)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            let names = caps
                .get(2)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            let offset = caps.get(0).map(|m| m.start()).unwrap_or(0);
            (options, names, offset)
        })
        .collect()
}

pub(crate) fn command_arg(src: &str, command: &str) -> Option<(String, usize)> {
    let starts = find_command_occurrences(src, command);
    for start in starts {
        let mut i = start + 1 + command.len();
        let bytes = src.as_bytes();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        // Optional [..] argument (e.g. \title[short]{long}).
        if bytes.get(i) == Some(&b'[') {
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
        }
        if bytes.get(i) == Some(&b'{') {
            if let Some((content, _)) = extract_braced(src, i) {
                return Some((content, start));
            }
        }
    }
    None
}

/// Find byte offsets where `\command` appears as a whole control word.
///
/// A LaTeX control word ends at the first non-letter character, so `\title{x}`
/// matches while `\titlecase` does not. This avoids regex look-ahead, which the
/// `regex` crate deliberately does not support.
pub(crate) fn find_command_occurrences(src: &str, command: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut search_from = 0usize;
    while let Some(found) = src[search_from..].find('\\') {
        let start = search_from + found;
        let name_start = start + 1;
        let name_end = name_start + command.len();
        if name_end <= src.len()
            && src[name_start..].starts_with(command)
            && src.is_char_boundary(name_end)
        {
            let next = src[name_end..].chars().next();
            let continues = next
                .map(|c| c.is_ascii_alphabetic() || c == '@' || c == '_')
                .unwrap_or(false);
            if !continues {
                out.push(start);
                search_from = name_end;
                continue;
            }
        }
        search_from = start + 1;
    }
    out
}

pub(crate) fn extract_braced(src: &str, open: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(open) != Some(&b'{') {
        return None;
    }
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((src[open + 1..i].to_string(), i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn contains_command(src: &str, command: &str) -> bool {
    !find_command_occurrences(src, command).is_empty()
}

pub(crate) fn remove_command(src: &str, command: &str) -> String {
    let occurrences = find_command_occurrences(src, command);
    if occurrences.is_empty() {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut last = 0usize;
    for start in occurrences {
        if start < last {
            continue;
        }
        let mut end = start + 1 + command.len();
        let bytes = src.as_bytes();
        // Skip an optional star, whitespace, and a single braced or bracketed
        // argument that belongs to the command.
        if bytes.get(end) == Some(&b'*') {
            end += 1;
        }
        if bytes.get(end) == Some(&b'[') {
            while end < bytes.len() && bytes[end] != b']' {
                end += 1;
            }
            end += 1;
        }
        let mut probe = end;
        while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
            probe += 1;
        }
        if bytes.get(probe) == Some(&b'{') {
            if let Some((_, close)) = extract_braced(src, probe) {
                end = close;
            }
        }
        out.push_str(&src[last..start]);
        last = end;
    }
    out.push_str(&src[last..]);
    out
}

pub(crate) fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '%' => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn first_line(src: &str) -> String {
    src.lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(120)
        .collect()
}

fn line_text(src: &str, line: usize) -> String {
    src.lines()
        .nth(line.saturating_sub(1))
        .unwrap_or("")
        .trim()
        .chars()
        .take(120)
        .collect()
}

/// 1-based line and column for a byte offset.
pub fn line_col(src: &str, byte: usize) -> (usize, usize) {
    let byte = byte.min(src.len());
    let before = &src[..byte];
    let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map(|s| s.chars().count())
        .unwrap_or(0)
        + 1;
    (line, column)
}

fn clean_metadata(src: &str, shim: Shim) -> String {
    let mut out = src.to_string();
    // Drop \thanks{...} and \footnote{...} from titles/authors.
    for command in ["thanks", "footnote"] {
        while let Some((_, start)) = command_arg(&out, command) {
            let open = out[start..].find('{').map(|i| start + i).unwrap_or(start);
            if let Some((_, end)) = extract_braced(&out, open) {
                out.replace_range(start..end, "");
            } else {
                break;
            }
        }
    }

    if shim == Shim::Ieee {
        return clean_ieee_metadata(&out);
    }

    out.replace("\\and", "  •  ").trim().to_string()
}

/// Flatten the IEEEtran author block into `names\n\naffiliation\n\naffiliation`.
///
/// IEEEtran splits authors across `\IEEEauthorblockN` (names) and
/// `\IEEEauthorblockA` (affiliations), with `\IEEEauthorrefmark{n}` linking the
/// two. FerriTeX renders that as a name line followed by one paragraph per
/// affiliation, which is visually equivalent and survives the Typst lowering.
fn clean_ieee_metadata(src: &str) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut blocks: Vec<String> = Vec::new();

    for (content, _) in collect_command_args(src, "IEEEauthorblockN") {
        names.push(collapse_lines(&strip_ieee_markup(&content)));
    }
    for (content, _) in collect_command_args(src, "IEEEauthorblockA") {
        let text = strip_ieee_markup(&content);
        // Keep `\\` as newlines so each affiliation line renders separately;
        // blank lines collapse to single breaks.
        let text = text.replace("\\\\", "\n");
        let cleaned = text
            .split('\n')
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !cleaned.is_empty() {
            blocks.push(cleaned);
        }
    }

    let mut lines: Vec<String> = Vec::new();
    if !names.is_empty() {
        lines.push(names.join(", "));
    } else {
        let fallback = strip_ieee_markup(src);
        let fallback = fallback.replace("\\\\", "\n");
        let fallback = fallback
            .split('\n')
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !fallback.is_empty() {
            lines.push(fallback);
        }
    }
    lines.extend(blocks);
    lines.join("\n\n").trim().to_string()
}

/// Remove IEEE-specific author macros but keep their visible arguments.
fn strip_ieee_markup(src: &str) -> String {
    let mut out = src.to_string();
    // `\IEEEauthorrefmark{1}` becomes a Unicode superscript so it survives
    // Typst's markup escaping without needing `#super[...]`.
    while let Some((content, start)) = command_arg(&out, "IEEEauthorrefmark") {
        let open = out[start..].find('{').map(|i| start + i).unwrap_or(start);
        if let Some((_, end)) = extract_braced(&out, open) {
            let mark = superscript(content.trim());
            out.replace_range(start..end, &mark);
        } else {
            break;
        }
    }
    for command in [
        "IEEEauthorblockN",
        "IEEEauthorblockA",
        "IEEEoverridecommandlockouts",
    ] {
        // These should already be removed by the caller, but be defensive.
        out = remove_command(&out, command);
    }
    out
}

/// Map ASCII markers such as `1`, `*`, or `a` onto Unicode superscripts.
fn superscript(src: &str) -> String {
    let mut out = String::new();
    for c in src.chars() {
        out.push(match c {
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
            '*' => '∗',
            'a' => 'ᵃ',
            'b' => 'ᵇ',
            'c' => 'ᶜ',
            'd' => 'ᵈ',
            'e' => 'ᵉ',
            other => other,
        });
    }
    out
}

fn collapse_lines(src: &str) -> String {
    src.split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn collect_command_args(src: &str, command: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut search = 0usize;
    while search < src.len() {
        let Some(rel) = src[search..].find(&format!("\\{command}")) else {
            break;
        };
        let start = search + rel;
        let after = start + 1 + command.len();
        let mut i = after;
        let bytes = src.as_bytes();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) == Some(&b'{') {
            if let Some((content, end)) = extract_braced(src, i) {
                out.push((content, start));
                search = end;
                continue;
            }
        }
        search = after;
    }
    out
}

// ---------------------------------------------------------------------------
// Class resolution
// ---------------------------------------------------------------------------

fn resolve_shim(class: &str, assets: &HashMap<String, Vec<u8>>) -> Result<Shim> {
    let lower = class.to_ascii_lowercase();
    if lower.contains("jakes") || lower == "resume" || lower.contains("resume") {
        return Ok(Shim::JakeResume);
    }
    if lower.contains("ieee") {
        return Ok(Shim::Ieee);
    }
    if matches!(
        lower.as_str(),
        "article"
            | "report"
            | "book"
            | "scrartcl"
            | "scrreprt"
            | "scrbook"
            | "amsart"
            | "amsbook"
            | "revtex4"
            | "revtex4-1"
            | "revtex4-2"
            | "elsarticle"
            | "llncs"
            | "acmart"
            | "memoir"
            | "extarticle"
            | "extreport"
            | "extbook"
    ) {
        return Ok(Shim::Classic);
    }
    if find_class_file(class, assets).is_some() {
        return Ok(Shim::Classic);
    }
    Err(FerriError::unsupported(
        format!(
            "document class `{class}` has no built-in shim and no local `{class}.cls` was supplied"
        ),
        format!("documentclass:{class}"),
        None,
        format!(
            "Add `{class}.cls` to the `assets` mapping, or install the full engine with \
             `pip install \"ferritex[full]\"` and pass engine=\"auto\"."
        ),
    ))
}

fn default_paper(shim: Shim) -> String {
    match shim {
        Shim::JakeResume | Shim::Ieee => "us-letter".into(),
        Shim::Classic => "a4".into(),
    }
}

fn default_font_size(shim: Shim) -> f64 {
    match shim {
        Shim::JakeResume => 10.5,
        Shim::Ieee => 10.0,
        Shim::Classic => 10.0,
    }
}

fn default_margins(shim: Shim) -> Margins {
    match shim {
        Shim::JakeResume => Margins {
            top: "0.5in".into(),
            bottom: "0.5in".into(),
            left: "0.5in".into(),
            right: "0.5in".into(),
        },
        Shim::Ieee => Margins {
            top: "0.75in".into(),
            bottom: "1in".into(),
            left: "0.62in".into(),
            right: "0.62in".into(),
        },
        Shim::Classic => Margins::default(),
    }
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

fn apply_geometry(
    options: &str,
    margins: &mut Margins,
    paper: &mut String,
    two_column: &mut bool,
    warnings: &mut Vec<String>,
    preamble: &str,
    offset: usize,
) {
    if options.trim().is_empty() {
        return;
    }
    for raw in split_geometry_options(options) {
        let option = raw.trim();
        if option.is_empty() {
            continue;
        }
        let (key, value) = option
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .unwrap_or((option, ""));
        match key {
            "margin" => {
                if is_length(value) {
                    *margins = Margins {
                        top: value.into(),
                        bottom: value.into(),
                        left: value.into(),
                        right: value.into(),
                    };
                } else {
                    warn_geometry(warnings, preamble, offset, option);
                }
            }
            "hmargin" => {
                if is_length(value) {
                    margins.left = value.into();
                    margins.right = value.into();
                } else {
                    warn_geometry(warnings, preamble, offset, option);
                }
            }
            "vmargin" => {
                if is_length(value) {
                    margins.top = value.into();
                    margins.bottom = value.into();
                } else {
                    warn_geometry(warnings, preamble, offset, option);
                }
            }
            "left" | "inner" => {
                if is_length(value) {
                    margins.left = value.into();
                }
            }
            "right" | "outer" => {
                if is_length(value) {
                    margins.right = value.into();
                }
            }
            "top" => {
                if is_length(value) {
                    margins.top = value.into();
                }
            }
            "bottom" => {
                if is_length(value) {
                    margins.bottom = value.into();
                }
            }
            "a4paper" => *paper = "a4".into(),
            "letterpaper" => *paper = "us-letter".into(),
            "legalpaper" => *paper = "us-legal".into(),
            "a5paper" => *paper = "a5".into(),
            "paper" => match value {
                "a4paper" => *paper = "a4".into(),
                "letterpaper" => *paper = "us-letter".into(),
                "legalpaper" => *paper = "us-legal".into(),
                "a5paper" => *paper = "a5".into(),
                _ => warn_geometry(warnings, preamble, offset, option),
            },
            "twocolumn" => *two_column = true,
            "onecolumn" => *two_column = false,
            "includehead" | "includefoot" | "includeheadfoot" | "head" | "foot" | "headsep"
            | "footskip" | "marginparwidth" | "marginparsep" | "centering" | "pass"
            | "showframe" | "verbose" | "dvips" | "pdftex" | "reset" | "asymmetric" | "twoside"
            | "bindingoffset" | "heightrounded" => {}
            _ => {
                if !value.is_empty() {
                    warn_geometry(warnings, preamble, offset, option);
                }
            }
        }
    }
}

fn split_geometry_options(options: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in options.chars() {
        match c {
            '{' => {
                depth += 1;
                current.push(c);
            }
            '}' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

fn warn_geometry(warnings: &mut Vec<String>, preamble: &str, offset: usize, option: &str) {
    let (line, _) = line_col(preamble, offset);
    warnings.push(format!(
        "geometry option `{option}` (line {line}) is not mapped in fast mode and was ignored"
    ));
}

/// Accept `1in`, `2.5cm`, `20mm`, `0.5\linewidth`, `\textwidth`, `3pc`.
pub(crate) fn is_length(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    if matches!(
        value,
        "\\linewidth" | "\\textwidth" | "\\columnwidth" | "\\hsize" | "\\paperwidth"
    ) {
        return true;
    }
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:\d+(?:\.\d+)?|\.\d+)\s*(?:pt|pc|in|cm|mm|em|ex|bp|sp|px)$").unwrap()
    });
    RE.is_match(value)
}

// ---------------------------------------------------------------------------
// Unsupported primitive scanning
// ---------------------------------------------------------------------------

struct UnsupportedPattern {
    regex: Regex,
    feature: &'static str,
    message: &'static str,
    hint: &'static str,
}

fn unsupported_patterns() -> &'static [UnsupportedPattern] {
    static PATTERNS: LazyLock<Vec<UnsupportedPattern>> = LazyLock::new(|| {
        let hint = "Install the full engine with `pip install \"ferritex[full]\"` and use \
                    engine=\"auto\" or engine=\"full\".";
        vec![
            UnsupportedPattern {
                regex: Regex::new(r"\\catcode\b").unwrap(),
                feature: "\\catcode",
                message: "raw character-code manipulation is not supported in fast mode",
                hint,
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\expandafter\b").unwrap(),
                feature: "\\expandafter",
                message: "TeX expansion primitives are not supported in fast mode",
                hint,
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\csname\b").unwrap(),
                feature: "\\csname",
                message: "dynamic control-sequence construction is not supported in fast mode",
                hint,
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\write18\b").unwrap(),
                feature: "\\write18",
                message: "shell execution and raw output streams are permanently disabled",
                hint: "FerriTeX never executes shell commands. Remove \\write18 or use a static document.",
            },
            UnsupportedPattern {
                regex: Regex::new(
                    r"\\usepackage\s*(?:\[[^\]]*\])?\s*\{\s*(?:pgfplots|tikz|minted|pstricks|pst-all|asymptote|pythontex|sagetex|lilypond|gnuplottex|shellesc)\s*\}",
                )
                .unwrap(),
                feature: "unsupported-package",
                message: "this package requires a full TeX engine",
                hint,
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\begin\s*\{\s*tikzpicture\s*\}").unwrap(),
                feature: "tikz",
                message: "TikZ pictures are not transpiled in fast mode",
                hint,
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\begin\s*\{\s*(?:axis|semilogxaxis|semilogyaxis|loglogaxis)\s*\}").unwrap(),
                feature: "pgfplots",
                message: "PGFPlots axes are not transpiled in fast mode",
                hint,
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\bibliography\s*\{").unwrap(),
                feature: "bibtex",
                message: "external .bib compilation is not available in fast mode",
                hint: "Inline a \\begin{thebibliography} block, or use engine=\"auto\" with the full engine.",
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\directlua\b|\\latelua\b").unwrap(),
                feature: "luatex",
                message: "Lua execution is not supported",
                hint: "FerriTeX never executes embedded code. Remove the Lua block.",
            },
            UnsupportedPattern {
                regex: Regex::new(r"\\special\s*\{").unwrap(),
                feature: "\\special",
                message: "raw driver-specific instructions are not supported",
                hint,
            },
        ]
    });
    &PATTERNS
}

fn scan_unsupported(latex: &str) -> Result<()> {
    for pattern in unsupported_patterns() {
        if let Some(m) = pattern.regex.find(latex) {
            let (line, _) = line_col(latex, m.start());
            return Err(FerriError::unsupported(
                pattern.message,
                pattern.feature,
                Some(line),
                pattern.hint,
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Macro extraction and recursion protection
// ---------------------------------------------------------------------------

/// Extract complete `\newcommand`/`\def`/`\DeclareMathOperator` definitions.
pub fn extract_macros(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &src[i..];
        let found = [
            "\\newcommand",
            "\\renewcommand",
            "\\providecommand",
            "\\DeclareMathOperator",
            "\\def",
        ]
        .iter()
        .filter_map(|cmd| rest.find(cmd).map(|p| (p, *cmd)))
        .min_by_key(|(p, _)| *p);
        let Some((offset, command)) = found else {
            break;
        };
        let start = i + offset;
        let after = start + command.len();
        let Some(end) = definition_end(src, after, command) else {
            i = after;
            continue;
        };
        let definition = src[start..end].trim().to_string();
        if !definition.is_empty() {
            out.push(definition);
        }
        i = end;
    }
    out
}

fn definition_end(src: &str, mut i: usize, command: &str) -> Option<usize> {
    let bytes = src.as_bytes();
    let skip_ws = |i: &mut usize| {
        while *i < bytes.len() && bytes[*i].is_ascii_whitespace() {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    if command == "\\def" {
        // \def\name<parameter text>{body}
        if bytes.get(i) != Some(&b'\\') {
            return None;
        }
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'@') {
            i += 1;
        }
        while i < bytes.len() && bytes[i] != b'{' {
            if bytes[i] == b'\\' {
                i += 2;
            } else {
                i += 1;
            }
        }
        let (_, end) = extract_braced(src, i)?;
        return Some(end);
    }

    // Optional star.
    if bytes.get(i) == Some(&b'*') {
        i += 1;
        skip_ws(&mut i);
    }

    // Macro name: {\name} or \name
    if bytes.get(i) == Some(&b'{') {
        let (_, end) = extract_braced(src, i)?;
        i = end;
    } else if bytes.get(i) == Some(&b'\\') {
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'@') {
            i += 1;
        }
    } else {
        return None;
    }
    skip_ws(&mut i);

    // Optional [n] and [default].
    while bytes.get(i) == Some(&b'[') {
        while i < bytes.len() && bytes[i] != b']' {
            i += 1;
        }
        i += 1;
        skip_ws(&mut i);
    }

    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let (_, end) = extract_braced(src, i)?;
    Some(end)
}

fn macro_name(definition: &str) -> Option<String> {
    let rest = definition.trim_start();
    let after_command = if let Some(stripped) = rest.strip_prefix("\\def") {
        stripped.trim_start()
    } else {
        let mut s = rest;
        for command in [
            "\\newcommand",
            "\\renewcommand",
            "\\providecommand",
            "\\DeclareMathOperator",
        ] {
            if let Some(stripped) = s.strip_prefix(command) {
                s = stripped;
                break;
            }
        }
        let s = s.trim_start().trim_start_matches('*').trim_start();
        if let Some(braced) = s.strip_prefix('{') {
            let name = braced.split('}').next().unwrap_or("");
            return Some(name.trim().trim_start_matches('\\').to_string());
        }
        s
    };
    let name: String = after_command
        .trim_start()
        .trim_start_matches('\\')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '@')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn macro_body(definition: &str) -> String {
    // The body is the last top-level balanced group in a definition.
    let bytes = definition.as_bytes();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                if depth == 1 {
                    if let Some(open) = start.take() {
                        groups.push((open, i));
                    }
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        i += 1;
    }
    if let Some((open, _)) = groups.last() {
        extract_braced(definition, *open)
            .map(|(body, _)| body)
            .unwrap_or_default()
    } else {
        String::new()
    }
}

/// Reject direct or mutual macro recursion before handing the document to the
/// converter. This is what turns `\def\a{\a}\a` into a clean error instead of a
/// stack overflow.
fn check_macro_recursion(definitions: &[String]) -> Result<()> {
    let mut macros: HashMap<String, String> = HashMap::new();
    for definition in definitions {
        if let Some(name) = macro_name(definition) {
            macros.insert(name, macro_body(definition));
        }
    }
    if macros.is_empty() {
        return Ok(());
    }

    static REF_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([A-Za-z@]+)").unwrap());

    fn visit(
        name: &str,
        macros: &HashMap<String, String>,
        visiting: &mut HashSet<String>,
        depth: usize,
    ) -> Result<()> {
        if depth > 64 {
            return Err(FerriError::compilation(
                "macro expansion depth limit exceeded",
                format!("macro `\\{name}` nests more than 64 levels deep"),
            ));
        }
        if !visiting.insert(name.to_string()) {
            return Err(FerriError::compilation(
                "macro expansion depth limit exceeded",
                format!("recursive macro definition detected at `\\{name}`"),
            ));
        }
        if let Some(body) = macros.get(name) {
            for cap in REF_RE.captures_iter(body) {
                let reference = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                if macros.contains_key(reference) {
                    visit(reference, macros, visiting, depth + 1)?;
                }
            }
        }
        visiting.remove(name);
        Ok(())
    }

    let mut visiting = HashSet::new();
    for name in macros.keys() {
        visit(name, &macros, &mut visiting, 0)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Body rewrites
// ---------------------------------------------------------------------------

fn inline_inputs(body: &str, assets: &HashMap<String, Vec<u8>>, depth: usize) -> Result<String> {
    if depth > 16 {
        return Err(FerriError::compilation(
            "\\input nesting limit exceeded",
            "more than 16 nested \\input/\\include directives",
        ));
    }
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(?:input|include)\s*\{\s*([^}]*?)\s*\}").unwrap());

    let mut out = String::with_capacity(body.len());
    let mut last = 0usize;
    for caps in RE.captures_iter(body) {
        let m = caps.get(0).unwrap();
        out.push_str(&body[last..m.start()]);
        let requested = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        let candidate = if requested.ends_with(".tex") {
            requested.to_string()
        } else {
            format!("{requested}.tex")
        };
        let resolved =
            resolve_asset(&candidate, assets).or_else(|| resolve_asset(requested, assets));
        match resolved {
            Some(key) => match assets
                .get(&key)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
            {
                Some(source) => {
                    let stripped = strip_comments(source);
                    scan_unsupported(&stripped)?;
                    let nested = inline_inputs(&stripped, assets, depth + 1)?;
                    out.push_str(&nested);
                }
                None => {
                    return Err(FerriError::asset_not_found(format!(
                        "{requested} (file is not valid UTF-8)"
                    )))
                }
            },
            None => {
                return Err(FerriError::asset_not_found(requested));
            }
        }
        last = m.end();
    }
    out.push_str(&body[last..]);
    Ok(out)
}

fn replace_hfill(body: &str) -> String {
    let body = body.replace("\\hfill", "\\hspace{\\fill}");
    body.replace("\\hrulefill", "\\hspace{\\fill}")
}

/// Rewrite IEEE-specific environments and macros into Typst that the
/// converter cannot produce on its own.
///
/// `tylax` knows nothing about `abstract` or `IEEEkeywords`, so both would come
/// through as literal environment text. This maps them to the bold, slightly
/// indented blocks the IEEE style calls for.
fn rewrite_ieee_blocks(body: String, raw: &mut RawBlocks) -> String {
    let mut body = body;

    // \begin{abstract}...\end{abstract}
    while let Some(start) = body.find("\\begin{abstract}") {
        let Some(end_rel) = body[start..].find("\\end{abstract}") else {
            break;
        };
        let inner_start = start + "\\begin{abstract}".len();
        let inner_end = start + end_rel;
        let content = body[inner_start..inner_end].trim().to_string();
        let placeholder = raw.push(format!(
            "#align(center)[#text(weight: \"bold\", size: 10pt)[Abstract]]\n\
             #set par(first-line-indent: 0pt)\n\
             #block(inset: (left: 1.2em, right: 1.2em))[{}]",
            content
        ));
        body.replace_range(start..inner_end + "\\end{abstract}".len(), &placeholder);
    }

    // \begin{IEEEkeywords}...\end{IEEEkeywords}
    while let Some(start) = body.find("\\begin{IEEEkeywords}") {
        let Some(end_rel) = body[start..].find("\\end{IEEEkeywords}") else {
            break;
        };
        let inner_start = start + "\\begin{IEEEkeywords}".len();
        let inner_end = start + end_rel;
        let content = body[inner_start..inner_end].trim().to_string();
        let placeholder = raw.push(format!(
            "#block(above: 0.8em, below: 1em)[\
             #text(weight: \"bold\", size: 9pt)[Index Terms]---{}]",
            content
        ));
        body.replace_range(start..inner_end + "\\end{IEEEkeywords}".len(), &placeholder);
    }

    // \IEEEauthorrefmark{n} anywhere else in the body becomes a superscript.
    body = body.replace("\\IEEEoverridecommandlockouts", "");
    for command in ["IEEEauthorblockN", "IEEEauthorblockA"] {
        body = remove_command(&body, command);
    }
    body
}

/// Rewrite the idiomatic resume pattern
/// `\begin{tabular*}{...}{l@{\extracolsep{\fill}}r}` into plain rows joined by
/// `\hfill`, which converts to a clean left/right aligned line instead of a
/// table full of empty cells.
fn rewrite_spaced_tabular(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    while let Some(rel) = body[i..].find("\\begin{tabular") {
        let start = i + rel;
        out.push_str(&body[i..start]);

        let is_star = body[start..].starts_with("\\begin{tabular*}");
        let env = if is_star { "tabular*" } else { "tabular" };
        let head_end = if is_star {
            "\\begin{tabular*}".len()
        } else {
            "\\begin{tabular}".len()
        };
        let mut cursor = start + head_end;

        // Optional [pos] before the arguments.
        cursor = skip_optional_group(body, cursor);
        let Some((_width, after_width)) = take_group(body, cursor) else {
            out.push_str(&body[start..start + head_end]);
            i = start + head_end;
            continue;
        };
        cursor = after_width;
        if is_star {
            cursor = skip_optional_group(body, cursor);
        }
        let Some((spec, after_spec)) = take_group(body, cursor) else {
            out.push_str(&body[start..start + head_end]);
            i = start + head_end;
            continue;
        };
        if !spec.contains("extracolsep") {
            out.push_str(&body[start..after_spec]);
            i = after_spec;
            continue;
        }

        let end_marker = format!("\\end{{{env}}}");
        let Some(end_rel) = body[after_spec..].find(&end_marker) else {
            out.push_str(&body[start..after_spec]);
            i = after_spec;
            continue;
        };
        let inner_end = after_spec + end_rel;
        let inner = &body[after_spec..inner_end];

        // Split rows on `\\` and cells on `&`, respecting nested braces.
        let mut rows = Vec::new();
        for row in split_top_level(inner, "\\\\") {
            let cells = split_top_level(&row, "&");
            let cells: Vec<String> = cells
                .into_iter()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .collect();
            if cells.is_empty() {
                continue;
            }
            rows.push(cells.join(" \\hfill "));
        }
        out.push_str(&rows.join(" \\\\\n"));
        i = inner_end + end_marker.len();
    }
    out.push_str(&body[i..]);
    out
}

fn skip_optional_group(src: &str, mut i: usize) -> usize {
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

pub(crate) fn take_group(src: &str, mut i: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let (content, end) = extract_braced(src, i)?;
    Some((content, end))
}

/// Split `src` on a top-level separator, ignoring separators inside braces.
pub(crate) fn split_top_level(src: &str, separator: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let bytes = src.as_bytes();
    let sep = separator.as_bytes();
    let mut depth = 0i32;
    let mut i = 0usize;
    while i < bytes.len() {
        if depth == 0 && bytes[i..].starts_with(sep) {
            out.push(std::mem::take(&mut current));
            i += sep.len();
            continue;
        }
        match bytes[i] {
            b'\\' => {
                // Copy an escape sequence (or the start of a row separator).
                current.push('\\');
                i += 1;
                if i < bytes.len() {
                    let ch = src[i..].chars().next().unwrap();
                    current.push(ch);
                    i += ch.len_utf8();
                }
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        let ch = src[i..].chars().next().unwrap();
        current.push(ch);
        i += ch.len_utf8();
    }
    out.push(current);
    out
}

fn rewrite_rules(body: &str, raw: &mut RawBlocks) -> String {
    let mut out = String::with_capacity(body.len());
    let mut i = 0usize;
    let bytes = body.as_bytes();
    while i < bytes.len() {
        let rest = &body[i..];
        if rest.starts_with("\\hrule") && !rest.starts_with("\\hrulefill") {
            out.push_str(&raw.push("#line(length: 100%, stroke: 0.4pt)"));
            i += "\\hrule".len();
            continue;
        }
        if rest.starts_with("\\rule") {
            let mut j = i + "\\rule".len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            // Optional [raise].
            if bytes.get(j) == Some(&b'[') {
                while j < bytes.len() && bytes[j] != b']' {
                    j += 1;
                }
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
            }
            if bytes.get(j) == Some(&b'{') {
                if let Some((width, after_width)) = extract_braced(body, j) {
                    let mut k = after_width;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if bytes.get(k) == Some(&b'{') {
                        if let Some((height, end)) = extract_braced(body, k) {
                            let width = typst_length(&width, true);
                            let height = typst_length(&height, false);
                            out.push_str(
                                &raw.push(format!("#line(length: {width}, stroke: {height})")),
                            );
                            i = end;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn typst_length(value: &str, horizontal: bool) -> String {
    let value = value.trim();
    let fraction = |factor: f64| {
        let pct = (factor * 100.0 * 1000.0).round() / 1000.0;
        format!("{pct}%")
    };
    if matches!(
        value,
        "\\linewidth" | "\\textwidth" | "\\columnwidth" | "\\hsize" | "\\paperwidth"
    ) {
        return "100%".into();
    }
    for base in [
        "\\linewidth",
        "\\textwidth",
        "\\columnwidth",
        "\\hsize",
        "\\paperwidth",
    ] {
        if let Some(prefix) = value.strip_suffix(base) {
            if let Ok(factor) = prefix.trim().trim_end_matches('*').parse::<f64>() {
                return fraction(factor);
            }
        }
    }
    if is_length(value) {
        return value.to_string();
    }
    if horizontal {
        "100%".into()
    } else {
        "0.4pt".into()
    }
}

fn resolve_includegraphics(body: &str, assets: &HashMap<String, Vec<u8>>) -> Result<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\includegraphics\s*(?:\[[^\]]*\])?\s*\{\s*([^}]*?)\s*\}").unwrap()
    });

    let mut out = String::with_capacity(body.len());
    let mut last = 0usize;
    for caps in RE.captures_iter(body) {
        let m = caps.get(0).unwrap();
        out.push_str(&body[last..m.start()]);
        let requested = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        match resolve_asset(requested, assets) {
            Some(resolved) => {
                // Keep the original optional argument, swap only the path.
                let original = m.as_str();
                let replaced = original.replace(requested, &resolved);
                out.push_str(&replaced);
            }
            None => return Err(FerriError::asset_not_found(requested)),
        }
        last = m.end();
    }
    out.push_str(&body[last..]);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn validate_braces(src: &str) -> Result<()> {
    let bytes = src.as_bytes();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'{' => stack.push(i),
            b'}' if stack.pop().is_none() => {
                let (line, column) = line_col(src, i);
                return Err(FerriError::syntax_at(
                    "unexpected closing brace `}`",
                    line,
                    column,
                    line_text(src, line),
                ));
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(open) = stack.pop() {
        let (line, column) = line_col(src, open);
        return Err(FerriError::syntax_at(
            "unclosed brace `{`",
            line,
            column,
            line_text(src, line),
        ));
    }
    Ok(())
}

fn validate_environments(src: &str) -> Result<()> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(begin|end)\s*\{\s*([A-Za-z*@]+)\s*\}").unwrap());
    let mut stack: Vec<(String, usize)> = Vec::new();
    for caps in RE.captures_iter(src) {
        let kind = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let name = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let offset = caps.get(0).map(|m| m.start()).unwrap_or(0);
        if kind == "begin" {
            stack.push((name.to_string(), offset));
        } else {
            match stack.pop() {
                Some((open, _)) if open == name => {}
                Some((open, open_offset)) => {
                    let (line, column) = line_col(src, offset);
                    let (open_line, _) = line_col(src, open_offset);
                    return Err(FerriError::syntax_at(
                        format!(
                            "mismatched environment: \\begin{{{open}}} (line {open_line}) closed by \\end{{{name}}}"
                        ),
                        line,
                        column,
                        line_text(src, line),
                    ));
                }
                None => {
                    let (line, column) = line_col(src, offset);
                    return Err(FerriError::syntax_at(
                        format!("\\end{{{name}}} without a matching \\begin"),
                        line,
                        column,
                        line_text(src, line),
                    ));
                }
            }
        }
    }
    if let Some((name, offset)) = stack.pop() {
        let (line, column) = line_col(src, offset);
        return Err(FerriError::syntax_at(
            format!("unclosed environment \\begin{{{name}}}"),
            line,
            column,
            line_text(src, line),
        ));
    }
    Ok(())
}

fn validate_math_delimiters(src: &str) -> Result<()> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut open: Option<usize> = None;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += 2;
                continue;
            }
            b'$' => {
                // Skip display math delimiters as a unit.
                if bytes.get(i + 1) == Some(&b'$') {
                    i += 2;
                    continue;
                }
                if open.is_some() {
                    open = None;
                } else {
                    open = Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(offset) = open {
        let (line, column) = line_col(src, offset);
        return Err(FerriError::syntax_at(
            "unclosed inline math delimiter `$`",
            line,
            column,
            line_text(src, line),
        ));
    }
    Ok(())
}

fn validate_left_right(src: &str) -> Result<()> {
    let lefts = find_command_occurrences(src, "left").len();
    let rights = find_command_occurrences(src, "right").len();
    if lefts != rights {
        let offset = find_command_occurrences(src, "right")
            .last()
            .copied()
            .unwrap_or_else(|| src.len().saturating_sub(1));
        let (line, column) = line_col(src, offset);
        return Err(FerriError::syntax_at(
            format!("unbalanced math delimiters: {lefts} \\left but {rights} \\right"),
            line,
            column,
            line_text(src, line),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(body: &str) -> String {
        format!("\\documentclass{{article}}\\begin{{document}}{body}\\end{{document}}")
    }

    #[test]
    fn parses_article_defaults() {
        let prepared = preprocess(&doc("Hello"), &HashMap::new(), None, None).unwrap();
        assert_eq!(prepared.shim, Shim::Classic);
        assert_eq!(prepared.paper, "a4");
        assert_eq!(prepared.font_size, 10.0);
    }

    #[test]
    fn parses_class_options_and_geometry() {
        let src = "\\documentclass[12pt,letterpaper,twocolumn]{article}\
                   \\usepackage[left=2cm,right=2cm,top=3cm,bottom=3cm]{geometry}\
                   \\begin{document}x\\end{document}";
        let prepared = preprocess(src, &HashMap::new(), None, None).unwrap();
        assert_eq!(prepared.paper, "us-letter");
        assert_eq!(prepared.font_size, 12.0);
        assert!(prepared.two_column);
        assert_eq!(prepared.margins.left, "2cm");
        assert_eq!(prepared.margins.top, "3cm");
    }

    #[test]
    fn detects_tikz() {
        let src = doc("\\begin{tikzpicture}\\draw (0,0) -- (1,1);\\end{tikzpicture}");
        let err = preprocess(&src, &HashMap::new(), None, None).unwrap_err();
        assert!(matches!(err, FerriError::Unsupported { .. }));
        assert_eq!(err.feature(), Some("tikz"));
    }

    #[test]
    fn detects_write18() {
        let src = doc("\\write18{rm -rf /}");
        let err = preprocess(&src, &HashMap::new(), None, None).unwrap_err();
        assert_eq!(err.feature(), Some("\\write18"));
    }

    #[test]
    fn rejects_path_traversal() {
        let mut assets = HashMap::new();
        assets.insert("../../etc/passwd".into(), vec![0]);
        let err = preprocess(&doc("x"), &assets, None, None).unwrap_err();
        assert!(matches!(err, FerriError::AssetNotFound { .. }));
    }

    #[test]
    fn detects_recursive_macro() {
        let src = "\\documentclass{article}\\def\\a{\\a}\\begin{document}\\a\\end{document}";
        let err = preprocess(src, &HashMap::new(), None, None).unwrap_err();
        assert!(matches!(err, FerriError::Compilation { .. }));
        assert!(err.to_string().contains("recursive macro"));
    }

    #[test]
    fn rejects_unbalanced_braces() {
        let src = doc("\\frac{1}{2");
        let err = preprocess(&src, &HashMap::new(), None, None).unwrap_err();
        assert!(matches!(err, FerriError::Syntax { .. }));
    }

    #[test]
    fn rejects_mismatched_environment() {
        let src = doc("\\begin{itemize}\\item x\\end{enumerate}");
        let err = preprocess(&src, &HashMap::new(), None, None).unwrap_err();
        assert!(err.to_string().contains("mismatched environment"));
    }

    #[test]
    fn rejects_missing_document_environment() {
        let err = preprocess("Hello", &HashMap::new(), None, None).unwrap_err();
        assert!(err.to_string().contains("missing \\begin{document}"));
    }

    #[test]
    fn extracts_macros() {
        let macros = extract_macros(
            "\\newcommand{\\R}{\\mathbb{R}}\n\\def\\x{1}\n\\newcommand{\\norm}[1]{\\left\\lVert#1\\right\\rVert}",
        );
        assert_eq!(macros.len(), 3);
        assert!(macros[0].contains("\\mathbb{R}"));
        assert!(macros[1].contains("\\def\\x"));
        assert!(macros[2].contains("\\lVert"));
    }

    #[test]
    fn rewrites_hfill() {
        assert_eq!(replace_hfill("a\\hfill b"), "a\\hspace{\\fill} b");
    }

    #[test]
    fn rewrites_text_scripts_without_dropping_the_argument() {
        let output = crate::converter::compile(
            &doc(r"A\textsubscript{2} B\textsuperscript{nd}"),
            &HashMap::new(),
            &crate::converter::CompileOptions::default(),
        )
        .unwrap();
        assert!(output.pdf.starts_with(b"%PDF-"));
        assert!(output.warnings.is_empty(), "{:?}", output.warnings);
        assert!(output.typst_source.contains("baseline: -0.2em)[2]"));
        assert!(output.typst_source.contains("baseline: 0.35em)[nd]"));
    }

    #[test]
    fn rewrites_color_without_duplicating_the_color_command() {
        let output = crate::converter::compile(
            &doc(r"{\color{red} hello}"),
            &HashMap::new(),
            &crate::converter::CompileOptions::default(),
        )
        .unwrap();
        assert!(output.pdf.starts_with(b"%PDF-"));
        assert!(output.warnings.is_empty(), "{:?}", output.warnings);
        assert_eq!(
            output
                .typst_source
                .to_ascii_lowercase()
                .matches("#text(fill: rgb(\"#ff0000\"))[hello]")
                .count(),
            1
        );
        assert!(!output.typst_source.contains(r"\color"));
    }

    #[test]
    fn rewrites_rule_to_raw_typst() {
        let mut raw = RawBlocks::default();
        let out = rewrite_rules("\\rule{0.5\\linewidth}{0.4pt}", &mut raw);
        assert!(out.starts_with("ZZFERRITEXBLOCKZZ"));
        assert_eq!(raw.inline[0], "#line(length: 50%, stroke: 0.4pt)");
    }

    #[test]
    fn resolves_extensionless_image() {
        let mut assets = HashMap::new();
        assets.insert("figs/plot.png".into(), vec![1]);
        let out = resolve_includegraphics("\\includegraphics{plot}", &assets).unwrap();
        assert_eq!(out, "\\includegraphics{figs/plot.png}");
    }

    #[test]
    fn rejects_unknown_class() {
        let src = "\\documentclass{myweirdclass}\\begin{document}x\\end{document}";
        let err = preprocess(src, &HashMap::new(), None, None).unwrap_err();
        assert!(matches!(err, FerriError::Unsupported { .. }));
    }

    #[test]
    fn accepts_local_class_file() {
        let src = "\\documentclass{myclass}\\begin{document}x\\end{document}";
        let mut assets = HashMap::new();
        assets.insert("myclass.cls".into(), b"\\newcommand{\\foo}{bar}".to_vec());
        let prepared = preprocess(src, &assets, None, None).unwrap();
        assert_eq!(prepared.shim, Shim::Classic);
        assert!(prepared.body.contains("\\newcommand{\\foo}"));
    }

    #[test]
    fn margin_override_wins() {
        let prepared = preprocess(&doc("x"), &HashMap::new(), Some("2cm"), None).unwrap();
        assert_eq!(prepared.margins.top, "2cm");
    }

    #[test]
    fn rejects_invalid_margin_override() {
        let err = preprocess(&doc("x"), &HashMap::new(), Some("wide"), None).unwrap_err();
        assert!(matches!(err, FerriError::Syntax { .. }));
    }
}
