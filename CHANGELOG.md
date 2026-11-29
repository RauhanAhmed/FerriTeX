# Changelog

Notable changes are recorded here using [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- In-memory LaTeX-to-PDF rendering for a supported subset, with embedded fonts,
  Python and Rust APIs, a file CLI, and parallel fast-mode batches.
- Optional native TeX rendering through a separate Tectonic wheel, with explicit
  engine selection and fallback on detected unsupported features.
- MCP compile and validate tools with a configurable output directory.
- Build and installed-wheel checks for Linux x86-64 and ARM64, macOS Intel and
  Apple Silicon, and Windows x64.

### Fixed

- Text subscript, superscript, and grouped-color conversion.
- Referenced asset discovery for local classes, images, and nested includes.
- Python 3.10 stable-ABI compatibility and structured fallback diagnostics.
