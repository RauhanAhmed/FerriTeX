# Changelog

Notable changes are recorded here using [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0]

### Added

- In-memory LaTeX-to-PDF rendering for a supported subset, with embedded fonts,
  Python and Rust APIs, a file CLI, and parallel fast-mode batches.
- Optional native TeX rendering through a separate Tectonic wheel, with explicit
  engine selection and fallback on detected unsupported features.
- MCP compile and validate tools with a configurable output directory.
- Build and installed-wheel checks for Linux x86-64 and ARM64, macOS Intel and
  Apple Silicon, and Windows x64.
- Fast-mode support for common section styles, headers and footers, scoped
  colors, side-by-side layouts, flexible tables, code listings, and STEM blocks.
- Embedded Inter and Font Awesome fonts, with visual fixtures for CVs, reports,
  and papers.

### Fixed

- Text subscript, superscript, and grouped-color conversion.
- Referenced asset discovery for local classes, images, and nested includes.
- Python 3.10 stable-ABI compatibility and structured fallback diagnostics.
- PyPI metadata validation so the `ferritex` distribution publishes cleanly.
- Hyperlink styling and equation references in fast mode. Packages such as
  `wrapfig` now report an unsupported feature so `auto` can use the full engine.
