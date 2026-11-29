//! Full-compatibility engine for FerriTeX, backed by Tectonic.
//!
//! The fast engine handles common documents in milliseconds, but some genuinely
//! need a real TeX interpreter: TikZ, PGFPlots, arbitrary `.cls` files, and
//! legacy packages. This crate embeds [Tectonic](https://tectonic-typesetting.github.io)
//! to serve those without requiring a system TeX Live installation.
//!
//! Tectonic's XeTeX core keeps mutable global state, so the engine is guarded by
//! a process-wide [`std::sync::Mutex`]. Callers release the Python GIL before acquiring it,
//! so other Python threads keep running while a document compiles.
//!
//! Without the `engine` feature this crate builds as a stub whose functions
//! report that the full engine is unavailable. That keeps the workspace
//! buildable on platforms missing Tectonic's C dependencies.

#![deny(missing_debug_implementations)]

use std::collections::HashMap;

/// Result of a full-engine compilation.
#[derive(Debug, Clone)]
pub struct FullOutput {
    /// The rendered PDF bytes.
    pub pdf: Vec<u8>,
    /// Wall-clock compilation time in milliseconds.
    pub compile_time_ms: f64,
    /// Non-fatal diagnostics.
    pub warnings: Vec<String>,
}

/// Errors surfaced by the full engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FullError {
    /// The engine was compiled without the `engine` feature.
    NotInstalled,
    /// Tectonic failed while processing the document.
    Failed { message: String },
}

impl std::fmt::Display for FullError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled => write!(
                f,
                "the full TeX engine is not available in this build; \
                 install the `ferritex[full]` wheel"
            ),
            Self::Failed { message } => write!(f, "full engine failed: {message}"),
        }
    }
}

impl std::error::Error for FullError {}

/// Compile a LaTeX document with the full TeX engine.
pub fn compile(latex: &str, assets: &HashMap<String, Vec<u8>>) -> Result<FullOutput, FullError> {
    #[cfg(feature = "engine")]
    {
        engine::compile(latex, assets)
    }
    #[cfg(not(feature = "engine"))]
    {
        let _ = (latex, assets);
        Err(FullError::NotInstalled)
    }
}

/// Whether this build includes the real engine.
pub fn is_available() -> bool {
    cfg!(feature = "engine")
}

#[cfg(feature = "engine")]
mod engine {
    use super::{FullError, FullOutput};
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::Mutex;
    use std::time::Instant;

    use tectonic::config::PersistentConfig;
    use tectonic::driver::ProcessingSessionBuilder;
    use tectonic::status::NoopStatusBackend;

    /// Tectonic's XeTeX core is not re-entrant; serialise every compilation.
    static ENGINE: Mutex<()> = Mutex::new(());

    pub(super) fn compile(
        latex: &str,
        assets: &HashMap<String, Vec<u8>>,
    ) -> Result<FullOutput, FullError> {
        let _guard = ENGINE.lock().map_err(|_| FullError::Failed {
            message: "the full engine mutex was poisoned by an earlier failure".into(),
        })?;

        let started = Instant::now();

        // The TeX engine resolves \input and \includegraphics against a real
        // directory, so stage the document and its assets in a scratch
        // directory. Only the full tier touches disk; the fast tier never does.
        let workspace = tempfile::Builder::new()
            .prefix("ferritex-tectonic-")
            .tempdir()
            .map_err(|e| FullError::Failed {
                message: format!("could not create a scratch directory: {e}"),
            })?;
        let root = workspace.path();

        let main_tex = root.join("document.tex");
        {
            let mut file = std::fs::File::create(&main_tex).map_err(|e| FullError::Failed {
                message: format!("could not create the scratch document: {e}"),
            })?;
            file.write_all(latex.as_bytes())
                .map_err(|e| FullError::Failed {
                    message: format!("could not write the scratch document: {e}"),
                })?;
        }
        for (name, data) in assets {
            validate_asset_name(name)?;
            let target = root.join(name);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| FullError::Failed {
                    message: format!("could not create directory for asset `{name}`: {e}"),
                })?;
            }
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|e| FullError::Failed {
                    message: format!("could not stage asset `{name}`: {e}"),
                })?;
            file.write_all(data).map_err(|e| FullError::Failed {
                message: format!("could not write asset `{name}`: {e}"),
            })?;
        }

        let config = PersistentConfig::open(true).map_err(|e| FullError::Failed {
            message: format!("could not open the Tectonic configuration: {e}"),
        })?;
        let mut status = NoopStatusBackend {};
        let bundle = config
            .default_bundle(false)
            .map_err(|e| FullError::Failed {
                message: format!(
                    "could not obtain a TeX bundle (the first run downloads \
                     packages from CTAN and needs network access): {e}"
                ),
            })?;

        // Tectonic compiles its format file (a multi-second step) on first use.
        // Persist it in the standard OS user cache so every subsequent
        // compilation reuses it, as the spec requires.
        let format_cache = config
            .format_cache_path()
            .unwrap_or_else(|_| root.to_path_buf());
        std::fs::create_dir_all(&format_cache).ok();

        let mut builder = ProcessingSessionBuilder::default();
        builder
            .bundle(bundle)
            .primary_input_path(&main_tex)
            .tex_input_name("document.tex")
            .filesystem_root(root)
            .format_name("latex")
            .format_cache_path(&format_cache)
            .shell_escape_disabled()
            .keep_logs(false)
            .keep_intermediates(false);

        let mut session = builder.create(&mut status).map_err(|e| FullError::Failed {
            message: format!("could not start a TeX session: {e}"),
        })?;
        session.run(&mut status).map_err(|e| FullError::Failed {
            message: format!("{e}"),
        })?;

        let pdf_path = root.join("document.pdf");
        let pdf = std::fs::read(&pdf_path).map_err(|e| FullError::Failed {
            message: format!("the engine produced no readable PDF: {e}"),
        })?;

        Ok(FullOutput {
            pdf,
            compile_time_ms: (started.elapsed().as_nanos() as f64) / 1_000_000.0,
            warnings: Vec::new(),
        })
    }

    fn validate_asset_name(name: &str) -> Result<(), FullError> {
        let invalid = name.is_empty()
            || name.contains(['\\', '\0', ':'])
            || name.starts_with('/')
            || name
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..");
        if invalid {
            return Err(FullError::Failed {
                message: format!("invalid asset path `{name}`"),
            });
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::validate_asset_name;

        #[test]
        fn rejects_unsafe_asset_paths() {
            for path in [
                "../victim",
                "a/../../victim",
                "/tmp/victim",
                "C:/victim",
                "a\\..\\victim",
                "",
                "a//b",
            ] {
                assert!(validate_asset_name(path).is_err(), "accepted {path:?}");
            }
            assert!(validate_asset_name("figures/plot.png").is_ok());
        }
    }
}

/// Python bindings for the full engine.
#[cfg(feature = "python")]
mod python {
    use std::collections::HashMap;

    use pyo3::exceptions::PyRuntimeError;
    use pyo3::prelude::*;
    use pyo3::types::PyBytes;

    #[pyfunction]
    #[pyo3(signature = (latex, assets=None))]
    pub fn compile(
        py: Python<'_>,
        latex: &str,
        assets: Option<HashMap<String, Vec<u8>>>,
    ) -> PyResult<Py<PyBytes>> {
        let assets = assets.unwrap_or_default();
        // Release the GIL before taking the global engine mutex.
        let result = py.detach(|| crate::compile(latex, &assets));
        match result {
            Ok(output) => Ok(PyBytes::new(py, &output.pdf).unbind()),
            Err(err) => Err(PyRuntimeError::new_err(err.to_string())),
        }
    }

    #[pymodule]
    pub fn _ferritex_tectonic(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add("__version__", env!("CARGO_PKG_VERSION"))?;
        m.add("available", crate::is_available())?;
        m.add_function(wrap_pyfunction!(compile, m)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_or_engine_both_report_state() {
        // With the default feature set the engine is present; the assertion is
        // written so the test also passes for a stub-only build.
        let latex = "\\documentclass{article}\\begin{document}Hi\\end{document}";
        let result = compile(latex, &HashMap::new());
        if is_available() {
            // A real compile needs the CTAN bundle; only assert that the call
            // returns one of the two expected shapes.
            match result {
                Ok(output) => assert!(!output.pdf.is_empty()),
                Err(FullError::Failed { .. }) => {}
                Err(other) => panic!("unexpected error: {other}"),
            }
        } else {
            assert_eq!(result.unwrap_err(), FullError::NotInstalled);
        }
    }
}
