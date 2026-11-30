//! # FerriTeX Core
//!
//! A pure-Rust, in-memory LaTeX-to-PDF engine. There is no TeX Live, no
//! temporary directory, and no subprocess: LaTeX is parsed into an AST by
//! [`tylax`], lowered to Typst markup with an academic stylesheet, and compiled
//! directly to PDF bytes by [`typst`] with embedded New Computer Modern fonts.
//!
//! ```
//! use ferritex_core::{compile, CompileOptions};
//! use std::collections::HashMap;
//!
//! let latex = r"\documentclass{article}
//! \begin{document}
//! \section{Hello}
//! In-memory PDF, $E = mc^2$.
//! \end{document}";
//!
//! let out = compile(latex, &HashMap::new(), &CompileOptions::default()).unwrap();
//! assert!(out.pdf.starts_with(b"%PDF-1."));
//! ```

#![deny(missing_debug_implementations)]

pub mod converter;
pub mod error;
mod fa_icons;
pub mod fonts;
pub mod preprocessor;
pub mod style;
pub mod world;

pub use converter::{compile, compile_batch, CompileOptions, CompileOutput};
pub use error::{FerriError, Result};
pub use preprocessor::{
    normalise_asset_path, normalise_assets, preprocess, PreparedDocument, Shim,
};
pub use world::FerriWorld;

/// The crate version, surfaced by the Python bindings.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
