//! Structured error types shared by every FerriTeX tier.
//!
//! The variants map one-to-one onto the Python exception hierarchy documented
//! in the product specification. Keeping the mapping in Rust (rather than in
//! Python) means the `ferritex-core` crate is useful on its own, without PyO3.

use std::fmt;

/// The single error type returned by every fallible FerriTeX operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FerriError {
    /// The input is not well-formed LaTeX (unbalanced braces, mismatched
    /// environments, odd number of math delimiters, empty input, ...).
    Syntax {
        message: String,
        line: Option<usize>,
        column: Option<usize>,
        snippet: Option<String>,
    },

    /// A primitive or package was used that the fast engine intentionally
    /// does not implement.
    Unsupported {
        message: String,
        feature: String,
        line: Option<usize>,
        hint: String,
    },

    /// An `\includegraphics` (or `\input`) target was not present in the
    /// in-memory asset map.
    AssetNotFound { message: String, asset_name: String },

    /// A failure inside the layout engine, or an internal panic caught at the
    /// FFI boundary.
    Compilation {
        message: String,
        engine: String,
        details: String,
    },
}

impl FerriError {
    pub fn syntax(message: impl Into<String>) -> Self {
        Self::Syntax {
            message: message.into(),
            line: None,
            column: None,
            snippet: None,
        }
    }

    pub fn syntax_at(
        message: impl Into<String>,
        line: usize,
        column: usize,
        snippet: impl Into<String>,
    ) -> Self {
        Self::Syntax {
            message: message.into(),
            line: Some(line),
            column: Some(column),
            snippet: Some(snippet.into()),
        }
    }

    pub fn unsupported(
        message: impl Into<String>,
        feature: impl Into<String>,
        line: Option<usize>,
        hint: impl Into<String>,
    ) -> Self {
        Self::Unsupported {
            message: message.into(),
            feature: feature.into(),
            line,
            hint: hint.into(),
        }
    }

    pub fn asset_not_found(asset_name: impl Into<String>) -> Self {
        let asset_name = asset_name.into();
        Self::AssetNotFound {
            message: format!(
                "asset `{asset_name}` was not found. Pass its bytes in the `assets` mapping."
            ),
            asset_name,
        }
    }

    pub fn compilation(message: impl Into<String>, details: impl Into<String>) -> Self {
        Self::Compilation {
            message: message.into(),
            engine: "fast".into(),
            details: details.into(),
        }
    }

    /// Stable machine-readable discriminant, used by the Python bindings.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Syntax { .. } => "LaTeXSyntaxError",
            Self::Unsupported { .. } => "UnsupportedFeatureError",
            Self::AssetNotFound { .. } => "AssetNotFoundError",
            Self::Compilation { .. } => "CompilationError",
        }
    }

    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Syntax { line, .. } | Self::Unsupported { line, .. } => *line,
            _ => None,
        }
    }

    pub fn column(&self) -> Option<usize> {
        match self {
            Self::Syntax { column, .. } => *column,
            _ => None,
        }
    }

    pub fn snippet(&self) -> Option<&str> {
        match self {
            Self::Syntax { snippet, .. } => snippet.as_deref(),
            _ => None,
        }
    }

    pub fn feature(&self) -> Option<&str> {
        match self {
            Self::Unsupported { feature, .. } => Some(feature),
            _ => None,
        }
    }

    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Unsupported { hint, .. } => Some(hint),
            _ => None,
        }
    }

    pub fn asset_name(&self) -> Option<&str> {
        match self {
            Self::AssetNotFound { asset_name, .. } => Some(asset_name),
            _ => None,
        }
    }

    pub fn engine(&self) -> Option<&str> {
        match self {
            Self::Compilation { engine, .. } => Some(engine),
            _ => None,
        }
    }

    pub fn details(&self) -> Option<&str> {
        match self {
            Self::Compilation { details, .. } => Some(details),
            _ => None,
        }
    }
}

impl fmt::Display for FerriError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                message,
                line,
                column,
                ..
            } => {
                if let Some(line) = line {
                    write!(f, "LaTeX syntax error at line {line}")?;
                    if let Some(column) = column {
                        write!(f, ", column {column}")?;
                    }
                    write!(f, ": {message}")
                } else {
                    write!(f, "LaTeX syntax error: {message}")
                }
            }
            Self::Unsupported {
                message,
                feature,
                line,
                ..
            } => {
                if let Some(line) = line {
                    write!(
                        f,
                        "unsupported feature `{feature}` at line {line}: {message}"
                    )
                } else {
                    write!(f, "unsupported feature `{feature}`: {message}")
                }
            }
            Self::AssetNotFound { message, .. } => write!(f, "{message}"),
            Self::Compilation {
                message, details, ..
            } => {
                if details.is_empty() {
                    write!(f, "compilation failed: {message}")
                } else {
                    write!(f, "compilation failed: {message}\n{details}")
                }
            }
        }
    }
}

impl std::error::Error for FerriError {}

impl From<std::io::Error> for FerriError {
    fn from(err: std::io::Error) -> Self {
        Self::compilation("I/O error", err.to_string())
    }
}

/// Convenient result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, FerriError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_stable() {
        assert_eq!(FerriError::syntax("x").kind(), "LaTeXSyntaxError");
        assert_eq!(
            FerriError::unsupported("x", "tikz", Some(3), "hint").kind(),
            "UnsupportedFeatureError"
        );
        assert_eq!(
            FerriError::asset_not_found("a.png").kind(),
            "AssetNotFoundError"
        );
        assert_eq!(FerriError::compilation("x", "y").kind(), "CompilationError");
    }

    #[test]
    fn display_includes_location() {
        let err = FerriError::syntax_at("unclosed brace", 4, 9, "\\frac{1}{2");
        assert_eq!(
            err.to_string(),
            "LaTeX syntax error at line 4, column 9: unclosed brace"
        );
    }
}
