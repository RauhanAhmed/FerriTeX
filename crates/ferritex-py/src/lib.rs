//! Python bindings for FerriTeX.
//!
//! The public Python surface lives in `python/ferritex/__init__.py`; this
//! extension module provides the native primitives it wraps:
//!
//! * `compile` and `compile_batch` — the hot paths, with the GIL released.
//! * [`CompileOptions`] — margin and font-size overrides.
//! * [`CompileResult`] — PDF bytes plus diagnostics.
//! * The structured exception hierarchy rooted at `FerriTeXError`.

use std::collections::HashMap;

use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

use ferritex_core as core;

create_exception!(
    _ferritex,
    FerriTeXError,
    PyException,
    "Base class for every FerriTeX failure."
);
create_exception!(
    _ferritex,
    LaTeXSyntaxError,
    FerriTeXError,
    "The LaTeX source is malformed."
);
create_exception!(
    _ferritex,
    UnsupportedFeatureError,
    FerriTeXError,
    "The document uses a feature the fast engine cannot transpile."
);
create_exception!(
    _ferritex,
    AssetNotFoundError,
    FerriTeXError,
    "An image, class file, or include target was missing from the asset mapping."
);
create_exception!(
    _ferritex,
    FullEngineNotInstalledError,
    FerriTeXError,
    "The full TeX engine was requested but is not installed."
);
create_exception!(
    _ferritex,
    CompilationError,
    FerriTeXError,
    "Layout or PDF export failed after successful parsing."
);

#[pymodule]
fn _ferritex(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", core::VERSION)?;
    m.add_class::<CompileOptions>()?;
    m.add_class::<CompileResult>()?;
    m.add_class::<BatchResult>()?;

    m.add("FerriTeXError", m.py().get_type::<FerriTeXError>())?;
    m.add("LaTeXSyntaxError", m.py().get_type::<LaTeXSyntaxError>())?;
    m.add(
        "UnsupportedFeatureError",
        m.py().get_type::<UnsupportedFeatureError>(),
    )?;
    m.add(
        "AssetNotFoundError",
        m.py().get_type::<AssetNotFoundError>(),
    )?;
    m.add(
        "FullEngineNotInstalledError",
        m.py().get_type::<FullEngineNotInstalledError>(),
    )?;
    m.add("CompilationError", m.py().get_type::<CompilationError>())?;

    m.add_function(wrap_pyfunction!(compile, m)?)?;
    m.add_function(wrap_pyfunction!(compile_batch, m)?)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Options and results
// ---------------------------------------------------------------------------

/// Per-compilation overrides that win over the document preamble.
#[pyclass(module = "ferritex._ferritex")]
#[derive(Debug, Clone, Default)]
pub struct CompileOptions {
    /// Uniform page margin, e.g. `"1in"` or `"2.5cm"`.
    #[pyo3(get, set)]
    pub margin: Option<String>,
    /// Base font size, e.g. `"11pt"`.
    #[pyo3(get, set)]
    pub font_size: Option<String>,
}

#[pymethods]
impl CompileOptions {
    #[new]
    #[pyo3(signature = (margin=None, font_size=None))]
    fn new(margin: Option<String>, font_size: Option<String>) -> Self {
        Self { margin, font_size }
    }

    fn __repr__(&self) -> String {
        format!(
            "CompileOptions(margin={:?}, font_size={:?})",
            self.margin, self.font_size
        )
    }
}

impl From<&CompileOptions> for core::CompileOptions {
    fn from(value: &CompileOptions) -> Self {
        core::CompileOptions {
            margin: value.margin.clone(),
            font_size: value.font_size.clone(),
        }
    }
}

/// The result of a successful compilation.
#[pyclass(module = "ferritex._ferritex", frozen)]
pub struct CompileResult {
    /// Raw PDF bytes.
    #[pyo3(get)]
    pub pdf: Py<PyBytes>,
    /// Non-fatal diagnostics collected during conversion and layout.
    #[pyo3(get)]
    pub warnings: Vec<String>,
    /// The intermediate Typst source, useful for debugging.
    #[pyo3(get)]
    pub typst_source: String,
    /// Number of pages in the produced PDF.
    #[pyo3(get)]
    pub page_count: usize,
    /// Wall-clock compilation time in milliseconds.
    #[pyo3(get)]
    pub compile_time_ms: f64,
}

#[pymethods]
impl CompileResult {
    fn __len__(&self) -> usize {
        self.page_count
    }

    fn __repr__(&self) -> String {
        format!(
            "CompileResult(pages={}, bytes={}, time_ms={:.2})",
            self.page_count,
            Python::attach(|py| self.pdf.as_bytes(py).len()),
            self.compile_time_ms
        )
    }

    /// Write the PDF to `path` and return the number of bytes written.
    fn save(&self, py: Python<'_>, path: &str) -> PyResult<usize> {
        let bytes = self.pdf.as_bytes(py);
        std::fs::write(path, bytes)
            .map_err(|e| pyo3::exceptions::PyOSError::new_err(e.to_string()))?;
        Ok(bytes.len())
    }
}

/// A batch of compiled documents, in input order.
#[pyclass(module = "ferritex._ferritex", frozen)]
pub struct BatchResult {
    #[pyo3(get)]
    pub results: Vec<Py<CompileResult>>,
}

#[pymethods]
impl BatchResult {
    fn __len__(&self) -> usize {
        self.results.len()
    }

    fn __iter__(slf: PyRef<'_, Self>, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let list = pyo3::types::PyList::new(py, slf.results.iter())?;
        Ok(list.call_method0("__iter__")?.unbind())
    }

    fn __getitem__(&self, py: Python<'_>, index: usize) -> PyResult<Py<CompileResult>> {
        self.results
            .get(index)
            .map(|r| r.clone_ref(py))
            .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("batch index out of range"))
    }
}

// ---------------------------------------------------------------------------
// Conversion helpers
// ---------------------------------------------------------------------------

fn assets_from_py(obj: Option<&Bound<'_, PyDict>>) -> PyResult<HashMap<String, Vec<u8>>> {
    let mut out = HashMap::new();
    if let Some(dict) = obj {
        for (key, value) in dict.iter() {
            let key: String = key.extract()?;
            let bytes: Vec<u8> = value.extract().map_err(|_| {
                pyo3::exceptions::PyTypeError::new_err(format!(
                    "asset `{key}` must be bytes, not {}",
                    value
                        .get_type()
                        .name()
                        .map(|n| n.to_string())
                        .unwrap_or_else(|_| "<unknown>".into())
                ))
            })?;
            out.insert(key, bytes);
        }
    }
    Ok(out)
}

fn map_error(py: Python<'_>, err: core::FerriError) -> PyErr {
    match err {
        core::FerriError::Syntax {
            message,
            line,
            column,
            snippet,
        } => {
            let mut text = message;
            if let Some(line) = line {
                text.push_str(&format!(" (line {line}"));
                if let Some(column) = column {
                    text.push_str(&format!(", column {column}"));
                }
                text.push(')');
            }
            if let Some(snippet) = snippet.as_ref().filter(|s| !s.trim().is_empty()) {
                text.push_str(&format!(": `{snippet}`"));
            }
            let exc = LaTeXSyntaxError::new_err(text);
            let value = exc.value(py);
            let _ = value.setattr("line", line);
            let _ = value.setattr("column", column);
            let _ = value.setattr("snippet", snippet);
            exc
        }
        core::FerriError::Unsupported {
            message,
            feature,
            line,
            hint,
        } => {
            let mut text = message;
            if !feature.is_empty() {
                text.push_str(&format!(" [feature: {feature}]"));
            }
            if let Some(line) = line {
                text.push_str(&format!(" (line {line})"));
            }
            if !hint.is_empty() {
                text.push_str(&format!(". Hint: {hint}"));
            }
            let exc = UnsupportedFeatureError::new_err(text);
            let value = exc.value(py);
            let _ = value.setattr("feature", feature);
            let _ = value.setattr("line", line);
            let _ = value.setattr("hint", hint);
            exc
        }
        core::FerriError::AssetNotFound {
            message,
            asset_name,
        } => {
            let exc = AssetNotFoundError::new_err(message);
            let _ = exc.value(py).setattr("asset_name", asset_name);
            exc
        }
        core::FerriError::Compilation {
            message,
            engine,
            details,
        } => {
            let mut text = message;
            if !engine.is_empty() {
                text.push_str(&format!(" [engine: {engine}]"));
            }
            if !details.is_empty() {
                text.push_str(&format!(": {details}"));
            }
            let exc = CompilationError::new_err(text);
            let value = exc.value(py);
            let _ = value.setattr("engine", engine);
            let _ = value.setattr("details", details);
            exc
        }
    }
}

fn to_py_result(py: Python<'_>, out: core::CompileOutput) -> PyResult<Py<CompileResult>> {
    Py::new(
        py,
        CompileResult {
            pdf: PyBytes::new(py, &out.pdf).unbind(),
            warnings: out.warnings,
            typst_source: out.typst_source,
            page_count: out.page_count,
            compile_time_ms: out.compile_time_ms,
        },
    )
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

/// Compile a LaTeX document to PDF bytes, entirely in memory.
#[pyfunction]
#[pyo3(signature = (latex, assets=None, options=None))]
fn compile(
    py: Python<'_>,
    latex: &str,
    assets: Option<&Bound<'_, PyDict>>,
    options: Option<&CompileOptions>,
) -> PyResult<Py<CompileResult>> {
    let assets = assets_from_py(assets)?;
    let opts = options.map(core::CompileOptions::from).unwrap_or_default();
    let result = py.detach(|| {
        // A panic anywhere in the engine must surface as a Python exception,
        // never as an abort or a crash inside the interpreter.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            core::compile(latex, &assets, &opts)
        }))
    });
    match result {
        Ok(Ok(out)) => to_py_result(py, out),
        Ok(Err(err)) => Err(map_error(py, err)),
        Err(panic) => Err(internal_panic(panic)),
    }
}

/// Compile many documents in parallel, preserving input order.
#[pyfunction]
#[pyo3(signature = (documents, assets=None, options=None))]
fn compile_batch(
    py: Python<'_>,
    documents: Vec<String>,
    assets: Option<&Bound<'_, PyDict>>,
    options: Option<&CompileOptions>,
) -> PyResult<Py<BatchResult>> {
    let assets = assets_from_py(assets)?;
    let opts = options.map(core::CompileOptions::from).unwrap_or_default();
    let result = py.detach(|| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            core::compile_batch(&documents, &assets, &opts)
        }))
    });
    match result {
        Ok(Ok(outputs)) => {
            let mut results = Vec::with_capacity(outputs.len());
            for out in outputs {
                results.push(to_py_result(py, out)?);
            }
            Py::new(py, BatchResult { results })
        }
        Ok(Err(err)) => Err(map_error(py, err)),
        Err(panic) => Err(internal_panic(panic)),
    }
}

/// Convert a caught Rust panic into a `CompilationError`.
fn internal_panic(panic: Box<dyn std::any::Any + Send>) -> PyErr {
    let detail = if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown internal panic".to_string()
    };
    CompilationError::new_err(format!(
        "internal engine panic caught at the FFI boundary [engine: fast]: {detail}. \
         This is a bug in FerriTeX; please report the input."
    ))
}
