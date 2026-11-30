//! Preamble parsing: colours, `titlesec`, page chrome, spacing, lists, fonts.
//!
//! Everything here is declarative: a package option or a `\setlength` is turned
//! into a Typst `#set`/`#show` rule by [`crate::style`]. Nothing in this module
//! touches the filesystem or allocates per-compilation state beyond the returned
//! struct.

use std::sync::LazyLock;

use regex::Regex;

use crate::error::{FerriError, Result};

/// Base text family selected by the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontFamily {
    /// New Computer Modern, the LaTeX default.
    #[default]
    Serif,
    /// The embedded sans-serif companion (Inter).
    Sans,
}

/// Per-level heading appearance derived from `\titleformat`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HeadingFormat {
    /// Font size in points, if the format changed it.
    pub size: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub smallcaps: bool,
    /// Typst colour expression, such as `darkblue`.
    pub color: Option<String>,
    /// Stroke width for a rule drawn under the heading.
    pub rule: Option<String>,
    /// Space above the heading.
    pub before: Option<String>,
    /// Space below the heading.
    pub after: Option<String>,
}

impl HeadingFormat {
    /// True when the format is indistinguishable from the built-in default.
    fn is_empty(&self) -> bool {
        self.size.is_none()
            && !self.bold
            && !self.italic
            && !self.smallcaps
            && self.color.is_none()
            && self.rule.is_none()
            && self.before.is_none()
            && self.after.is_none()
    }
}

/// Paragraph-level typography.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParStyle {
    /// First-line indent, or `None` to keep the class default.
    pub indent: Option<String>,
    /// Space between paragraphs.
    pub spacing: Option<String>,
    /// Baseline leading.
    pub leading: Option<String>,
}

/// Default list geometry, optionally overridden by `\setlist`.
#[derive(Debug, Clone, PartialEq)]
pub struct ListStyle {
    pub indent: String,
    pub body_indent: String,
    pub spacing: String,
    /// Typst marker content for `itemize`, without brackets.
    pub marker: Option<String>,
    /// Typst numbering pattern for `enumerate`.
    pub numbering: Option<String>,
}

impl Default for ListStyle {
    fn default() -> Self {
        Self {
            indent: "1.6em".into(),
            body_indent: "0.6em".into(),
            spacing: "0.32em".into(),
            marker: None,
            numbering: None,
        }
    }
}

/// Column width for a lowered `tabular`.
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnWidth {
    /// `l`, `c`, `r`, or an unconstrained column.
    Auto,
    /// A proportional fraction of the text width, rendered as a percentage.
    Fraction(f64),
    /// A fractional share of the remaining width, rendered as `Nfr`.
    Fr(f64),
    /// A fixed length.
    Fixed(String),
}

/// Geometry captured from one `tabular`-family environment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableSpec {
    pub columns: Vec<ColumnWidth>,
    /// Grid-line indices that carried a `|` in the source specification.
    pub vlines: Vec<usize>,
    /// Per-column Typst alignment (`left`, `center`, `right`).
    pub align: Vec<String>,
    /// `(row, colour)` pairs from `\rowcolor`.
    pub row_colors: Vec<(usize, String)>,
    /// `(row, column, colour)` triples from `\cellcolor`.
    pub cell_colors: Vec<(usize, usize, String)>,
}

/// Everything the preamble contributes to the generated Typst stylesheet.
#[derive(Debug, Clone, Default)]
pub struct Style {
    pub enumitem: bool,
    pub column_ratio: Option<f64>,
    pub colors: Vec<(String, String)>,
    pub headings: Vec<Option<HeadingFormat>>,
    pub numbering: Option<String>,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub headrule: Option<String>,
    pub par: ParStyle,
    pub list: ListStyle,
    pub family: FontFamily,
    pub table_inset: Option<String>,
    pub theorems: Vec<(String, String)>,
    pub table_specs: Vec<TableSpec>,
}

/// Packages that cannot be approximated without silently changing the layout.
///
/// These are rejected so `engine="auto"` can route them to the full engine.
const REJECTED_PACKAGES: &[(&str, &str)] = &[
    (
        "wrapfig",
        "text wrapped around figures changes every line break",
    ),
    (
        "pdfpages",
        "embedding external PDF pages needs a PDF reader",
    ),
    ("rotating", "rotated floats need a page transformation"),
    ("pdflscape", "landscape pages need a page transformation"),
    (
        "algorithm2e",
        "algorithm floats are a separate layout language",
    ),
    (
        "algorithmicx",
        "algorithm floats are a separate layout language",
    ),
    (
        "algpseudocode",
        "algorithm floats are a separate layout language",
    ),
    (
        "forest",
        "forest trees are drawn by a dedicated layout engine",
    ),
    ("circuitikz", "circuitikz is a TikZ drawing package"),
    ("chemfig", "chemfig is a drawing package"),
    ("biblatex", "biblatex needs an external bibliography run"),
    ("tikz", "TikZ pictures are not transpiled in fast mode"),
    ("pgfplots", "PGFPlots axes are not transpiled in fast mode"),
    ("minted", "minted needs an external highlighter"),
    ("pstricks", "pstricks is a PostScript drawing package"),
    (
        "tabulary",
        "tabulary chooses column widths with a separate layout pass",
    ),
    (
        "supertabular",
        "supertabular breaks tables across pages with its own float model",
    ),
    (
        "xtab",
        "xtab breaks tables across pages with its own float model",
    ),
    (
        "ltxtable",
        "ltxtable combines longtable and tabularx layout",
    ),
    ("animate", "animate embeds JavaScript-driven animations"),
    ("media9", "media9 embeds external media"),
    ("pdfcomment", "pdfcomment writes PDF annotations"),
    (
        "adjustbox",
        "adjustbox applies scaling and clipping to arbitrary boxes",
    ),
    (
        "afterpage",
        "afterpage schedules content around page boundaries",
    ),
    (
        "threeparttable",
        "threeparttable coordinates table notes and captions",
    ),
    ("diagbox", "diagbox draws diagonal table cell headers"),
    ("tabu", "tabu has its own column and rule layout rules"),
    (
        "lineno",
        "line numbering depends on the final paragraph layout",
    ),
    (
        "transparent",
        "the transparent package changes PDF graphics state",
    ),
];

/// Packages with native/tylax handling or no active layout in the fast tier.
const QUIET_PACKAGES: &[&str] = &[
    "inputenc",
    "fontenc",
    "lmodern",
    "microtype",
    "babel",
    "polyglossia",
    "csquotes",
    "etoolbox",
    "calc",
    "ifthen",
    "xparse",
    "comment",
    "amsmath",
    "amssymb",
    "amsthm",
    "mathtools",
    "bm",
    "mathrsfs",
    "cancel",
    "physics",
    "graphicx",
    "booktabs",
    "xcolor",
    "colortbl",
    "array",
    "multirow",
    "makecell",
    "hhline",
    "url",
    "xurl",
    "doi",
    "orcidlink",
    "caption",
    "subcaption",
    "float",
    "textcomp",
    "ulem",
    "soul",
    "soulutf8",
    "textgreek",
    "upgreek",
    "lastpage",
    "fancyhdr",
    "titlesec",
    "enumitem",
    "parskip",
    "setspace",
    "multicol",
    "paracol",
    "tabularx",
    "longtable",
    "verbatim",
    "listings",
    "fancyvrb",
    "tcolorbox",
    "siunitx",
    "cleveref",
    "natbib",
    "cite",
    "hyperref",
    "fontawesome5",
    "helvet",
    "lato",
    "roboto",
    "sourcesanspro",
    "cmbright",
    "geometry",
    "ragged2e",
    "placeins",
    "flafter",
    "emptypage",
    "subfigure",
];

/// Parse the preamble into a [`Style`], rejecting packages that would be
/// silently mangled.
pub fn parse_style(preamble: &str, warnings: &mut Vec<String>) -> Result<Style> {
    reject_packages(preamble)?;
    warn_unknown_packages(preamble, warnings);

    let colors = parse_colors(preamble, warnings);
    let mut headings = vec![None, None, None];
    parse_titleformats(preamble, &mut headings);
    parse_titlespacing(preamble, &mut headings);

    let (numbering, header, footer, headrule) = parse_page_chrome(preamble);
    let mut par = parse_par(preamble);
    if par.indent.is_none()
        && (numbering.as_deref() == Some("none")
            || (headings.iter().any(Option::is_some) && preamble.contains("\\section*")))
    {
        par.indent = Some("0pt".into());
    }
    let enumitem = super::parse_usepackage(preamble)
        .iter()
        .any(|(_, names, _)| names.split(',').any(|name| name.trim() == "enumitem"));
    let list = parse_lists(preamble);
    let family = parse_family(preamble);
    let table_inset = parse_arraystretch(preamble);
    let theorems = parse_theorems(preamble);
    let table_specs = Vec::new();
    let column_ratio = super::command_arg(preamble, "columnratio")
        .and_then(|(value, _)| value.trim().parse::<f64>().ok())
        .filter(|ratio| *ratio > 0.0 && *ratio < 1.0);

    Ok(Style {
        enumitem,
        column_ratio,
        colors,
        headings,
        numbering,
        header,
        footer,
        headrule,
        par,
        list,
        family,
        table_inset,
        theorems,
        table_specs,
    })
}

fn reject_packages(preamble: &str) -> Result<()> {
    for (options, names, _) in crate::preprocessor::parse_usepackage(preamble) {
        let _ = options;
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if let Some((_, reason)) = REJECTED_PACKAGES.iter().find(|(p, _)| *p == name) {
                return Err(FerriError::unsupported(
                    format!("package `{name}` is not supported in fast mode: {reason}"),
                    format!("package:{name}"),
                    None,
                    "Install the full engine with `pip install \"ferritex[full]\"` and use \
                     engine=\"auto\" or engine=\"full\".",
                ));
            }
        }
    }
    Ok(())
}

fn warn_unknown_packages(preamble: &str, warnings: &mut Vec<String>) {
    for (_, names, _) in crate::preprocessor::parse_usepackage(preamble) {
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if REJECTED_PACKAGES.iter().any(|(p, _)| *p == name) || QUIET_PACKAGES.contains(&name) {
                continue;
            }
            warnings.push(format!(
                "package `{name}` is not natively supported in fast mode and was ignored"
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

/// Built-in `xcolor` names, so `\textcolor{lightgray}` resolves in Typst.
const NAMED_COLORS: &[(&str, &str)] = &[
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("red", "#ff0000"),
    ("green", "#00ff00"),
    ("blue", "#0000ff"),
    ("cyan", "#00ffff"),
    ("magenta", "#ff00ff"),
    ("yellow", "#ffff00"),
    ("gray", "#808080"),
    ("grey", "#808080"),
    ("darkgray", "#a9a9a9"),
    ("lightgray", "#d3d3d3"),
    ("brown", "#a52a2a"),
    ("lime", "#00ff00"),
    ("olive", "#808000"),
    ("orange", "#ffa500"),
    ("pink", "#ffc0cb"),
    ("purple", "#800080"),
    ("teal", "#008080"),
    ("violet", "#ee82ee"),
    ("navy", "#000080"),
    ("maroon", "#800000"),
    ("aqua", "#00ffff"),
    ("fuchsia", "#ff00ff"),
    ("silver", "#c0c0c0"),
    ("NavyBlue", "#000080"),
    ("RoyalBlue", "#4169e1"),
    ("SkyBlue", "#87ceeb"),
    ("ProcessBlue", "#0085c0"),
    ("ForestGreen", "#228b22"),
    ("PineGreen", "#01796f"),
    ("SeaGreen", "#2e8b57"),
    ("LimeGreen", "#32cd32"),
    ("YellowGreen", "#9acd32"),
    ("OrangeRed", "#ff4500"),
    ("Bittersweet", "#c04f17"),
    ("RedOrange", "#ff5349"),
    ("BrickRed", "#b03a2e"),
    ("Maroon", "#800000"),
    ("Magenta", "#ff00ff"),
    ("Violet", "#8000ff"),
    ("Purple", "#800080"),
    ("Plum", "#8000a0"),
    ("Orchid", "#af72d5"),
    ("Thistle", "#d8bfd8"),
    ("Lavender", "#e6e6fa"),
    ("Periwinkle", "#ccccff"),
    ("CornflowerBlue", "#6495ed"),
    ("MidnightBlue", "#191970"),
    ("Cerulean", "#00a2e3"),
    ("TealBlue", "#008080"),
    ("Turquoise", "#40e0d0"),
    ("Aquamarine", "#7fffd4"),
    ("Emerald", "#50c878"),
    ("JungleGreen", "#29ab87"),
    ("YellowOrange", "#ffae42"),
    ("Goldenrod", "#daa520"),
    ("Dandelion", "#f0e130"),
    ("Apricot", "#fbceb1"),
    ("Peach", "#ffcba4"),
    ("Melon", "#fdbcb4"),
    ("Salmon", "#fa8072"),
    ("CarnationPink", "#ffa6c9"),
    ("WildStrawberry", "#ff43a4"),
    ("RubineRed", "#d10056"),
    ("Mahogany", "#c04000"),
    ("RawSienna", "#d68a59"),
    ("Sepia", "#704214"),
    ("Tan", "#d2b48c"),
    ("BurntOrange", "#cc5500"),
];

fn parse_colors(preamble: &str, warnings: &mut Vec<String>) -> Vec<(String, String)> {
    let mut out = Vec::new();

    static DEFINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\\definecolor\s*\{\s*([^}]*?)\s*\}\s*\{\s*([A-Za-z]+)\s*\}\s*\{\s*([^}]*?)\s*\}",
        )
        .unwrap()
    });
    for caps in DEFINE.captures_iter(preamble) {
        let name = sanitize_ident(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
        // The model is case-sensitive in xcolor: `RGB` takes 0-255 integers
        // while `rgb` takes 0-1 fractions.
        let model = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
        let spec = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        match parse_color_spec(&model, spec) {
            Some(value) => upsert_color(&mut out, &name, value),
            None => warnings.push(format!(
                "colour `{name}` uses an unsupported {model} specification and was ignored"
            )),
        }
    }

    static COLORLET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\colorlet\s*\{\s*([^}]*?)\s*\}\s*\{\s*([^}]*?)\s*\}").unwrap()
    });
    for caps in COLORLET.captures_iter(preamble) {
        let name = sanitize_ident(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
        let target = caps.get(2).map(|m| m.as_str()).unwrap_or("").trim();
        if let Some(value) = resolve_color(target, &out) {
            upsert_color(&mut out, &name, value);
        } else if let Some(value) = parse_color_expression(target) {
            upsert_color(&mut out, &name, value);
        } else {
            warnings.push(format!(
                "colour alias `{name}` -> `{target}` could not be resolved"
            ));
        }
    }

    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

fn upsert_color(colors: &mut Vec<(String, String)>, name: &str, value: String) {
    if name.is_empty() {
        return;
    }
    if let Some(slot) = colors.iter_mut().find(|(n, _)| n == name) {
        slot.1 = value;
    } else {
        colors.push((name.to_string(), value));
    }
}

fn resolve_color(name: &str, colors: &[(String, String)]) -> Option<String> {
    let name = sanitize_ident(name);
    colors
        .iter()
        .find(|(n, _)| n == &name)
        .map(|(_, v)| v.clone())
}

/// Parse a `\definecolor` model/specification pair into a Typst expression.
pub(super) fn parse_color_spec(model: &str, spec: &str) -> Option<String> {
    let parts: Vec<f64> = spec
        .split(',')
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .collect();
    match model {
        // `RGB` and `HTML` take integers; `rgb` takes fractions.
        "rgb" if parts.len() == 3 => Some(hex_expr(&[
            (parts[0] * 255.0).round(),
            (parts[1] * 255.0).round(),
            (parts[2] * 255.0).round(),
        ])),
        "RGB" if parts.len() == 3 => Some(hex_expr(&parts)),
        "Gray" | "gray" | "grey" if parts.len() == 1 => {
            let v = (parts[0] * 255.0).round();
            Some(hex_expr(&[v, v, v]))
        }
        "cmyk" if parts.len() == 4 => {
            let (c, m, y, k) = (parts[0], parts[1], parts[2], parts[3]);
            Some(hex_expr(&[
                ((1.0 - c) * (1.0 - k) * 255.0).round(),
                ((1.0 - m) * (1.0 - k) * 255.0).round(),
                ((1.0 - y) * (1.0 - k) * 255.0).round(),
            ]))
        }
        "HTML" | "html" => {
            let hex = spec.trim().trim_start_matches('#');
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                Some(format!("rgb(\"#{}\")", hex.to_ascii_uppercase()))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Parse a loose colour expression such as `blue!20!white`.
pub(crate) fn parse_color_expression(src: &str) -> Option<String> {
    let src = src.trim();
    if src.is_empty() {
        return None;
    }
    if let Some(rest) = src.strip_prefix('#') {
        if rest.len() == 6 && rest.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(format!("rgb(\"#{}\")", rest.to_ascii_uppercase()));
        }
    }
    if let Some((name, percent)) = src.split_once('!') {
        let base = NAMED_COLORS
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
            .map(|(_, hex)| *hex)?;
        let (percent, remainder) = match percent.split_once('!') {
            Some((p, r)) => (p, Some(r)),
            None => (percent, None),
        };
        let amount: f64 = percent.trim().parse().ok()?;
        let other = remainder
            .and_then(|r| {
                NAMED_COLORS
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(r.trim()))
                    .map(|(_, hex)| *hex)
            })
            .unwrap_or("#ffffff");
        return Some(mix_hex(base, other, amount / 100.0));
    }
    NAMED_COLORS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(src))
        .map(|(_, hex)| format!("rgb(\"{}\")", hex.to_ascii_uppercase()))
}

fn hex_expr(rgb: &[f64]) -> String {
    let clamp = |v: f64| v.clamp(0.0, 255.0).round() as u8;
    format!(
        "rgb(\"#{:02X}{:02X}{:02X}\")",
        clamp(rgb[0]),
        clamp(rgb[1]),
        clamp(rgb[2])
    )
}

fn mix_hex(base: &str, other: &str, amount: f64) -> String {
    let parse = |hex: &str| -> [f64; 3] {
        let hex = hex.trim_start_matches('#');
        let channel = |i: usize| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .map(f64::from)
                .unwrap_or(0.0)
        };
        [channel(0), channel(2), channel(4)]
    };
    let a = parse(base);
    let b = parse(other);
    let amount = amount.clamp(0.0, 1.0);
    hex_expr(&[
        a[0] * amount + b[0] * (1.0 - amount),
        a[1] * amount + b[1] * (1.0 - amount),
        a[2] * amount + b[2] * (1.0 - amount),
    ])
}

/// Restrict a colour name to a Typst identifier.
pub fn sanitize_ident(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out
        .chars()
        .next()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(true)
    {
        out.insert(0, 'c');
    }
    out
}

// ---------------------------------------------------------------------------
// titlesec
// ---------------------------------------------------------------------------

fn heading_level(name: &str) -> Option<usize> {
    match name.trim().trim_start_matches('\\') {
        "section" => Some(0),
        "subsection" => Some(1),
        "subsubsection" => Some(2),
        _ => None,
    }
}

fn parse_titleformats(preamble: &str, headings: &mut [Option<HeadingFormat>]) {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\titleformat(\*)?\s*\{\s*\\([A-Za-z]+)\s*\}\s*(?:\[[^\]]*\]\s*)?").unwrap()
    });
    for caps in RE.captures_iter(preamble) {
        let Some(level) = heading_level(&caps[2]) else {
            continue;
        };
        let Some((format, mut end)) = super::take_group(preamble, caps.get(0).unwrap().end())
        else {
            continue;
        };
        let mut style = headings[level].clone().unwrap_or_default();
        apply_format_commands(&format, &mut style);
        if caps.get(1).is_none() {
            for _ in 0..3 {
                let Some((_, next)) = super::take_group(preamble, end) else {
                    break;
                };
                end = next;
            }
            if let Some((after, _)) = preamble[end..]
                .trim_start()
                .strip_prefix('[')
                .and_then(|s| s.split_once(']'))
            {
                if after.contains("\\titlerule") || after.contains("\\hrule") {
                    style.rule = Some("0.4pt".into());
                }
            }
        }
        headings[level] = Some(style);
    }
}

fn apply_format_commands(format: &str, style: &mut HeadingFormat) {
    static COMMAND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[A-Za-z]+").unwrap());
    for token in COMMAND.find_iter(format).map(|m| m.as_str()) {
        match token {
            "\\bfseries" | "\\bf" | "\\textbf" | "\\strong" => style.bold = true,
            "\\itshape" | "\\it" | "\\emph" | "\\textit" => style.italic = true,
            "\\scshape" | "\\sc" | "\\textsc" => style.smallcaps = true,
            "\\mdseries" | "\\normalfont" => {}
            _ => {}
        }
        if let Some(size) = size_command(token) {
            style.size = Some(size);
        }
        if token.starts_with("\\color") {
            if let Some(start) = format.find("\\color") {
                let rest = &format[start + "\\color".len()..];
                let rest = rest.trim_start();
                if let Some(inner) = rest.strip_prefix('{') {
                    if let Some(end) = inner.find('}') {
                        style.color = Some(sanitize_ident(&inner[..end]));
                    }
                } else if let Some(bracket) = rest.strip_prefix('[') {
                    if let Some(end) = bracket.find(']') {
                        if let Some(spec) = bracket[end + 1..].trim_start().strip_prefix('{') {
                            if let Some(close) = spec.find('}') {
                                if let Some(value) = parse_color_expression(spec[..close].trim()) {
                                    style.color = Some(value);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    static COLOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\color(?:\[[^\]]*\])?\s*\{\s*([^}]*?)\s*\}").unwrap());
    if let Some(caps) = COLOR.captures(format) {
        let name = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        if !name.is_empty() {
            style.color = Some(sanitize_ident(name));
        }
    }
}

/// LaTeX size command as a multiple of the base size.
fn size_command(token: &str) -> Option<f64> {
    match token {
        "\\tiny" => Some(0.5),
        "\\scriptsize" => Some(0.7),
        "\\footnotesize" => Some(0.8),
        "\\small" => Some(0.9),
        "\\normalsize" => Some(1.0),
        "\\large" => Some(1.2),
        "\\Large" => Some(1.44),
        "\\LARGE" => Some(1.728),
        "\\huge" => Some(2.07),
        "\\Huge" => Some(2.488),
        _ => None,
    }
}

fn parse_titlespacing(preamble: &str, headings: &mut [Option<HeadingFormat>]) {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\\titlespacing\*?\s*\{\s*\\([A-Za-z]+)\s*\}\s*\{([^{}]*)\}\s*\{([^{}]*)\}\s*\{([^{}]*)\}",
        )
        .unwrap()
    });
    for caps in RE.captures_iter(preamble) {
        let Some(level) = heading_level(caps.get(1).map(|m| m.as_str()).unwrap_or("")) else {
            continue;
        };
        let before = caps.get(3).map(|m| m.as_str()).unwrap_or("").trim();
        let after = caps.get(4).map(|m| m.as_str()).unwrap_or("").trim();
        let mut style = headings[level].clone().unwrap_or_default();
        if is_typst_length(before) {
            style.before = Some(before.to_string());
        }
        if is_typst_length(after) {
            style.after = Some(after.to_string());
        }
        headings[level] = Some(style);
    }

    // Drop formats that turned out to be empty so the default stays in place.
    for slot in headings.iter_mut() {
        if slot.as_ref().map(HeadingFormat::is_empty).unwrap_or(false) {
            *slot = None;
        }
    }
}

/// Accept a length that Typst understands.
pub fn is_typst_length(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^-?(?:\d+(?:\.\d+)?|\.\d+)\s*(?:pt|pc|in|cm|mm|em|ex|bp|sp|px|%)$").unwrap()
    });
    RE.is_match(value) || matches!(value, "0")
}

// ---------------------------------------------------------------------------
// Page chrome
// ---------------------------------------------------------------------------

/// Combine the three `fancyhdr` slots into one Typst header or footer.
fn compose_chrome(parts: [Option<String>; 3]) -> Option<String> {
    let [left, center, right] = parts;
    if left.is_none() && center.is_none() && right.is_none() {
        return None;
    }
    if usize::from(left.is_some()) + usize::from(center.is_some()) + usize::from(right.is_some())
        > 1
    {
        return Some(format!(
            "#grid(columns: (1fr, auto, 1fr), align: (left, center, right))[{}][{}][{}]",
            left.unwrap_or_default(),
            center.unwrap_or_default(),
            right.unwrap_or_default()
        ));
    }
    if let Some(center) = center {
        return Some(format!("#align(center)[{center}]"));
    }
    if let Some(left) = left {
        return Some(format!("#align(left)[{left}]"));
    }
    right.map(|right| format!("#align(right)[{right}]"))
}

fn parse_page_chrome(
    preamble: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let mut numbering = None;
    let mut headrule = None;

    static PAGENUM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\pagenumbering\s*\{\s*([^}]*?)\s*\}").unwrap());
    if let Some(caps) = PAGENUM.captures(preamble) {
        let style = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        numbering = match style {
            "gobble" | "none" => Some("none".into()),
            "arabic" => Some("1".into()),
            "roman" => Some("i".into()),
            "Roman" => Some("I".into()),
            "alph" => Some("a".into()),
            "Alph" => Some("A".into()),
            _ => numbering,
        };
    }

    static PAGESTYLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(?:this)?pagestyle\s*\{\s*([^}]*?)\s*\}").unwrap());
    for caps in PAGESTYLE.captures_iter(preamble) {
        if caps.get(1).map(|m| m.as_str()).unwrap_or("") == "empty" {
            numbering = Some("none".into());
        }
    }

    // fancyhdr places content in three slots per head and foot.
    let mut header_parts: [Option<String>; 3] = [None, None, None];
    let mut footer_parts: [Option<String>; 3] = [None, None, None];

    for (command, is_foot, index) in [
        ("lhead", false, 0usize),
        ("chead", false, 1),
        ("rhead", false, 2),
        ("lfoot", true, 0),
        ("cfoot", true, 1),
        ("rfoot", true, 2),
    ] {
        if let Some((content, _)) = crate::preprocessor::command_arg(preamble, command) {
            let rendered = inline_typst(&content);
            if !rendered.is_empty() {
                if is_foot {
                    footer_parts[index] = Some(rendered);
                } else {
                    header_parts[index] = Some(rendered);
                }
            }
        }
    }

    static FANCY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\fancy(?:head|foot)\s*\[\s*([LCR])\s*\]\s*\{([^{}]*)\}").unwrap()
    });
    for caps in FANCY.captures_iter(preamble) {
        let slot = caps.get(1).map(|m| m.as_str()).unwrap_or("C");
        let content = inline_typst(caps.get(2).map(|m| m.as_str()).unwrap_or(""));
        if content.is_empty() {
            continue;
        }
        let is_foot = caps
            .get(0)
            .map(|m| m.as_str().contains("foot"))
            .unwrap_or(false);
        let index = match slot {
            "L" => 0,
            "R" => 2,
            _ => 1,
        };
        if is_foot {
            footer_parts[index] = Some(content);
        } else {
            header_parts[index] = Some(content);
        }
    }

    let header = compose_chrome(header_parts);
    let footer = compose_chrome(footer_parts);

    static HEADRULE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\(?:renewcommand|setlength)\s*\{\s*\\headrulewidth\s*\}\s*\{\s*([^}]*?)\s*\}")
            .unwrap()
    });
    if let Some(caps) = HEADRULE.captures(preamble) {
        let value = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        headrule = if is_typst_length(value)
            && value
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .trim()
                .parse::<f64>()
                .is_ok_and(|n| n > 0.0)
        {
            Some(value.to_string())
        } else {
            None
        };
    }

    (numbering, header, footer, headrule)
}

/// Convert a short header/footer string into Typst markup.
///
/// Headers are declarative strings, not documents, so this handles the small
/// set of commands that appear there instead of running a second conversion.
pub fn inline_typst(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src.trim();

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("\\thepage") {
            out.push_str("#context counter(page).display()");
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\today") {
            out.push_str("#datetime.today().display(\"[month repr:long] [day], [year]\")");
            rest = after;
            continue;
        }
        let mut matched = false;
        for (command, open, close) in [
            ("\\textbf", "*", "*"),
            ("\\textit", "_", "_"),
            ("\\emph", "_", "_"),
            ("\\textsc", "#smallcaps[", "]"),
            ("\\texttt", "`", "`"),
        ] {
            if let Some(after) = rest.strip_prefix(command) {
                let after = after.trim_start();
                if let Some(inner) = after.strip_prefix('{') {
                    if let Some(end) = matching_brace(inner) {
                        let content = inline_typst(&inner[..end]);
                        out.push_str(open);
                        out.push_str(&content);
                        out.push_str(close);
                        rest = &inner[end + 1..];
                        matched = true;
                        break;
                    }
                }
            }
        }
        if matched {
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\ ") {
            out.push(' ');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\quad") {
            out.push_str("#h(1em)");
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\qquad") {
            out.push_str("#h(2em)");
            rest = after;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        match ch {
            '\\' => {
                // Unknown control word: drop it but keep scanning.
                let word: String = rest[1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .collect();
                rest = &rest[1 + word.len()..];
            }
            '#' | '*' | '_' | '$' | '@' | '<' | '>' | '`' | '[' | ']' => {
                out.push('\\');
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
            '~' => {
                out.push(' ');
                rest = &rest[1..];
            }
            _ => {
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
    }

    out.trim().to_string()
}

fn matching_brace(src: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in src.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Spacing, lists, family, theorems
// ---------------------------------------------------------------------------

fn parse_par(preamble: &str) -> ParStyle {
    let mut par = ParStyle::default();
    let parskip = crate::preprocessor::parse_usepackage(preamble)
        .iter()
        .any(|(_, names, _)| names.split(',').any(|n| n.trim() == "parskip"));
    if parskip {
        par.indent = Some("0pt".into());
        par.spacing = Some("0.8em".into());
    }

    static INDENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\setlength\s*\{\s*\\parindent\s*\}\s*\{\s*([^}]*?)\s*\}").unwrap()
    });
    if let Some(caps) = INDENT.captures(preamble) {
        let value = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        if is_typst_length(value) {
            par.indent = Some(value.to_string());
        }
    }
    static PARSKIP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\setlength\s*\{\s*\\parskip\s*\}\s*\{\s*([^}]*?)\s*\}").unwrap()
    });
    if let Some(caps) = PARSKIP.captures(preamble) {
        let value = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        if is_typst_length(value) {
            par.spacing = Some(value.to_string());
        }
    }

    let mut stretch = 1.0f64;
    if preamble.contains("\\onehalfspacing") {
        stretch = 1.5;
    }
    if preamble.contains("\\doublespacing") {
        stretch = 2.0;
    }
    static SETSTRETCH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(?:setstretch|linespread)\s*\{\s*([0-9.]+)\s*\}").unwrap());
    if let Some(caps) = SETSTRETCH.captures(preamble) {
        if let Some(value) = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok()) {
            stretch = value;
        }
    }
    if (stretch - 1.0).abs() > f64::EPSILON {
        let leading = 0.65 * stretch;
        par.leading = Some(format!("{}em", round2(leading)));
    }

    par
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn parse_lists(preamble: &str) -> ListStyle {
    let mut list = ListStyle::default();
    static SETLIST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\setlist\s*(?:\[\s*([^\]]*?)\s*\])?\s*\{([^{}]*)\}").unwrap()
    });
    for caps in SETLIST.captures_iter(preamble) {
        let target = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if !target.is_empty() && !target.contains("itemize") && !target.contains("enumerate") {
            continue;
        }
        apply_list_options(caps.get(2).map(|m| m.as_str()).unwrap_or(""), &mut list);
    }

    static LABELITEM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\renewcommand\*?\s*\{\s*\\labelitemi\s*\}\s*\{\s*([^}]*?)\s*\}").unwrap()
    });
    if let Some(caps) = LABELITEM.captures(preamble) {
        let marker = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        if !marker.is_empty() {
            list.marker = Some(marker.to_string());
        }
    }
    list
}

/// Apply `enumitem` key/value options to a [`ListStyle`].
pub fn apply_list_options(options: &str, list: &mut ListStyle) {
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
            "leftmargin" => {
                list.indent = if value == "*" {
                    "1.2em".into()
                } else if is_typst_length(value) {
                    value.to_string()
                } else {
                    list.indent.clone()
                };
            }
            "labelindent" | "labelsep" => {
                if is_typst_length(value) {
                    list.body_indent = value.to_string();
                }
            }
            "itemsep" | "parsep" => {
                if value == "0pt" || value == "0ex" {
                    list.spacing = "0.1em".into();
                } else if is_typst_length(value) {
                    list.spacing = value.to_string();
                }
            }
            "noitemsep" | "nosep" => list.spacing = "0.1em".into(),
            "label" => {
                let marker = value
                    .trim()
                    .trim_start_matches('$')
                    .trim_end_matches('$')
                    .trim();
                let marker = match marker {
                    "\\textbullet" | "•" => "•".to_string(),
                    "--" | "–" => "–".to_string(),
                    "\\textendash" => "–".to_string(),
                    "\\textasteriskcentered" => "*".to_string(),
                    other => other.trim_matches(['(', ')', '[', ']']).to_string(),
                };
                if !marker.is_empty() {
                    list.marker = Some(marker);
                }
            }
            "labelwidth" | "topsep" | "partopsep" | "itemindent" | "rightmargin" => {}
            _ => {}
        }
    }
}

fn parse_family(preamble: &str) -> FontFamily {
    let sans_packages = [
        "helvet",
        "lato",
        "roboto",
        "sourcesanspro",
        "cmbright",
        "opensans",
        "raleway",
        "montserrat",
        "inter",
        "noto",
        "firasans",
        "sourcesans",
    ];
    if crate::preprocessor::parse_usepackage(preamble)
        .iter()
        .any(|(_, names, _)| {
            names
                .split(',')
                .map(str::trim)
                .any(|n| sans_packages.contains(&n))
        })
    {
        return FontFamily::Sans;
    }
    if preamble.contains("\\renewcommand{\\familydefault}{\\sfdefault}")
        || preamble.contains("\\renewcommand*{\\familydefault}{\\sfdefault}")
        || preamble.contains("\\renewcommand \\familydefault {\\sfdefault}")
        || preamble.contains("\\familydefault}{\\sfdefault")
    {
        return FontFamily::Sans;
    }
    FontFamily::Serif
}

fn parse_arraystretch(preamble: &str) -> Option<String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\renewcommand\*?\s*\{\s*\\arraystretch\s*\}\s*\{\s*([0-9.]+)\s*\}").unwrap()
    });
    let caps = RE.captures(preamble)?;
    let factor = caps.get(1)?.as_str().parse::<f64>().ok()?;
    let inset = 4.0 * factor;
    Some(format!("{}pt", round2(inset)))
}

fn parse_theorems(preamble: &str) -> Vec<(String, String)> {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\newtheorem\*?\s*\{\s*([^}]*?)\s*\}\s*(?:\[[^\]]*\]\s*)?\{\s*([^}]*?)\s*\}")
            .unwrap()
    });
    RE.captures_iter(preamble)
        .filter_map(|caps| {
            let env = caps.get(1)?.as_str().trim().to_string();
            let label = caps.get(2)?.as_str().trim().to_string();
            if env.is_empty() || label.is_empty() {
                return None;
            }
            Some((env, inline_typst(&label)))
        })
        .collect()
}
