"""FerriTeX — in-memory, Rust-backed LaTeX to PDF.

Compile LaTeX to PDF without TeX Live: no 4 GB install, no subprocesses, no
temporary files. The fast engine lowers LaTeX to Typst and renders PDF bytes
directly in memory, so a typical two-page document finishes in milliseconds.

    >>> import ferritex
    >>> pdf = ferritex.compile(r"\\documentclass{article}\\begin{document}Hi\\end{document}")
    >>> pdf.startswith(b"%PDF-")
    True

Two engines are available:

* ``"fast"`` (default) — the pure-Rust in-memory engine. Handles
  article/report/book, math, tables, images, Jake's Resume and IEEEtran.
* ``"full"`` — the optional ``ferritex-tectonic`` companion wheel, for TikZ,
  PGFPlots, custom classes and anything else the fast engine declines.
* ``"auto"`` — try ``"fast"``, then transparently retry with ``"full"`` when the
  document uses an unsupported primitive and the full engine is installed.
"""

from __future__ import annotations

import time
from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Literal

from ._ferritex import (
    AssetNotFoundError,
    BatchResult,
    CompilationError,
    CompileOptions,
    CompileResult,
    FerriTeXError,
    LaTeXSyntaxError,
    UnsupportedFeatureError,
    __version__,
)
from ._ferritex import (
    FullEngineNotInstalledError as _NativeFullEngineNotInstalledError,
)
from ._ferritex import (
    compile as _compile_fast,
)
from ._ferritex import (
    compile_batch as _compile_batch_fast,
)
from .assets import referenced_assets


class FullEngineNotInstalledError(_NativeFullEngineNotInstalledError, ImportError):
    """``engine="full"`` was requested but the companion wheel is absent.

    Inherits :class:`ImportError` as well, so ``except ImportError`` catches it,
    matching the documented error taxonomy.
    """


__all__ = [
    "MISSING_ENGINE_HINT",
    "AssetNotFoundError",
    "BatchResult",
    "CompilationError",
    "CompileOptions",
    "CompileResult",
    "DetailedResult",
    "Engine",
    "FerriTeXError",
    "FullEngineNotInstalledError",
    "LaTeXSyntaxError",
    "UnsupportedFeatureError",
    "__version__",
    "compile",
    "compile_batch",
    "compile_detailed",
    "compile_file",
    "compile_files",
    "validate",
]

Engine = Literal["fast", "full", "auto"]

MISSING_ENGINE_HINT = (
    "The full TeX engine is not installed. FerriTeX's fast engine handles "
    "article/report/book, math, tables, images, Jake's Resume and IEEEtran "
    "out of the box. For TikZ, PGFPlots, minted or a custom class, run: "
    'pip install "ferritex[full]"'
)


@dataclass(slots=True)
class DetailedResult:
    """A compilation result with engine provenance and optional debug output."""

    pdf: bytes
    engine_used: str
    compile_time_ms: float
    warnings: list[str] = field(default_factory=list)
    page_count: int = 0
    typst_source: str | None = None


# ---------------------------------------------------------------------------
# Engine backend resolution
# ---------------------------------------------------------------------------


def _full_backend():
    """Return the tectonic backend module, or ``None`` if it is not installed."""
    try:
        import ferritex_tectonic
    except ImportError:
        return None
    return ferritex_tectonic if ferritex_tectonic.available else None


def _ensure_full_available() -> None:
    if _full_backend() is None:
        error = FullEngineNotInstalledError(MISSING_ENGINE_HINT)
        error.install_command = 'pip install "ferritex[full]"'
        raise error


def _count_pdf_pages(pdf: bytes) -> int:
    """Best-effort page count from raw PDF bytes without a PDF library."""
    import re

    # The page tree's `/Count n` is the most reliable cheap signal.
    counts = [int(m.group(1)) for m in re.finditer(rb"/Count\s+(\d+)", pdf)]
    if counts:
        return max(counts)
    # Fall back to counting page objects.
    pages = len(re.findall(rb"/Type\s*/Page[^s]", pdf))
    return pages or 1


def _run_full(latex: str, assets: Mapping[str, bytes] | None) -> tuple[bytes, list[str], float]:
    backend = _full_backend()
    if backend is None:
        error = FullEngineNotInstalledError(MISSING_ENGINE_HINT)
        error.install_command = 'pip install "ferritex[full]"'
        raise error
    started = time.perf_counter()
    try:
        pdf = backend.compile(latex, dict(assets or {}))
    except FerriTeXError:
        raise
    except Exception as exc:
        error = CompilationError(f"the full TeX engine failed: {exc} (engine: full)")
        error.engine = "full"
        error.details = str(exc)
        raise error from exc
    elapsed = (time.perf_counter() - started) * 1000.0
    return bytes(pdf), [], elapsed


def _check_engine(engine: str) -> None:
    if engine not in ("fast", "full", "auto"):
        raise ValueError(f"engine must be 'fast', 'full' or 'auto', not {engine!r}")


# ---------------------------------------------------------------------------
# Fast engine helpers
# ---------------------------------------------------------------------------


def _fast_detailed(
    latex: str,
    assets: Mapping[str, bytes] | None,
    options: CompileOptions | None,
    *,
    debug: bool,
) -> DetailedResult:
    result = _compile_fast(latex, dict(assets) if assets is not None else None, options)
    return DetailedResult(
        pdf=result.pdf,
        engine_used="fast",
        compile_time_ms=result.compile_time_ms,
        warnings=list(result.warnings),
        page_count=result.page_count,
        typst_source=result.typst_source if debug else None,
    )


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------


def compile(
    latex: str,
    engine: Engine = "fast",
    assets: Mapping[str, bytes] | None = None,
    margin: str | None = None,
    font_size: str | None = None,
    *,
    options: CompileOptions | None = None,
) -> bytes:
    """Compile LaTeX source to PDF bytes, entirely in memory.

    Args:
        latex: A complete document, from ``\\documentclass`` to ``\\end{document}``.
        engine: ``"fast"`` (default), ``"full"`` or ``"auto"``.
        assets: In-memory files keyed by relative path, such as
            ``{"fig.png": b"..."}`` or ``{"custom.cls": b"..."}``. Keys may not
            escape the asset root.
        margin: Uniform margin override, such as ``"1in"`` or ``"2.5cm"``.
        font_size: Base font size override, such as ``"11pt"``.
        options: A :class:`CompileOptions` instance; keyword overrides win.

    Returns:
        The rendered PDF as raw ``bytes``.

    Raises:
        LaTeXSyntaxError: The source is malformed. Never triggers a fallback.
        UnsupportedFeatureError: A feature the fast engine cannot transpile and
            the full engine is unavailable.
        AssetNotFoundError: A referenced asset is missing.
        FullEngineNotInstalledError: ``engine="full"`` without the companion wheel.
        CompilationError: Layout or PDF export failed after parsing.

    Example:
        >>> import ferritex
        >>> pdf = ferritex.compile(
        ...     r"\\documentclass{article}\\begin{document}Hello\\end{document}"
        ... )
        >>> len(pdf) > 1000
        True
    """
    return compile_detailed(latex, engine, assets, margin, font_size, options=options).pdf


def compile_detailed(
    latex: str,
    engine: Engine = "fast",
    assets: Mapping[str, bytes] | None = None,
    margin: str | None = None,
    font_size: str | None = None,
    *,
    options: CompileOptions | None = None,
    debug: bool = False,
) -> DetailedResult:
    """Compile and return a :class:`DetailedResult` with engine provenance."""
    _check_engine(engine)
    opts = _merge_options(options, margin, font_size)

    if engine == "full":
        if opts is not None and (opts.margin is not None or opts.font_size is not None):
            raise ValueError("margin and font_size overrides are not supported by the full engine")
        _ensure_full_available()
        pdf, warnings, elapsed = _run_full(latex, assets)
        return DetailedResult(
            pdf=pdf,
            engine_used="full",
            compile_time_ms=elapsed,
            warnings=warnings,
            page_count=_count_pdf_pages(pdf),
        )

    if engine == "fast":
        return _fast_detailed(latex, assets, opts, debug=debug)

    # engine == "auto": fast first, then fall back only on UnsupportedFeatureError.
    try:
        return _fast_detailed(latex, assets, opts, debug=debug)
    except UnsupportedFeatureError as fast_error:
        if _full_backend() is None:
            if hasattr(fast_error, "add_note"):
                fast_error.add_note(MISSING_ENGINE_HINT)
            else:
                fast_error.args = (f"{fast_error}\n\n{MISSING_ENGINE_HINT}",)
            raise
        if opts is not None and (opts.margin is not None or opts.font_size is not None):
            raise ValueError(
                "margin and font_size overrides are not supported by the full engine"
            ) from fast_error
        pdf, warnings, elapsed = _run_full(latex, assets)
        warnings.insert(0, f"fast engine declined: {fast_error}")
        return DetailedResult(
            pdf=pdf,
            engine_used="full",
            compile_time_ms=elapsed,
            warnings=warnings,
            page_count=_count_pdf_pages(pdf),
        )


def compile_file(
    input_path: str | Path,
    output_path: str | Path | None = None,
    engine: Engine = "auto",
    *,
    assets: Mapping[str, bytes] | None = None,
    include_sibling_assets: bool = True,
    margin: str | None = None,
    font_size: str | None = None,
    options: CompileOptions | None = None,
) -> Path:
    """Compile a ``.tex`` file, loading sibling assets, and return the PDF path.

    When ``output_path`` is omitted the PDF is written next to the source with a
    ``.pdf`` suffix. Referenced local files are discovered under the source
    directory unless ``include_sibling_assets`` is false. Explicit assets win.
    """
    source = Path(input_path)
    latex = source.read_text(encoding="utf-8")
    merged = dict(assets or {})
    if include_sibling_assets:
        merged = referenced_assets(source, latex, supplied=merged)

    pdf = compile(
        latex,
        engine,
        merged,
        margin,
        font_size,
        options=options,
    )
    out = Path(output_path) if output_path is not None else source.with_suffix(".pdf")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(pdf)
    return out


def compile_batch(
    documents: Iterable[str],
    engine: Engine = "fast",
    assets: Mapping[str, bytes] | None = None,
    max_workers: int | None = None,
    *,
    margin: str | None = None,
    font_size: str | None = None,
    options: CompileOptions | None = None,
) -> list[bytes]:
    """Compile many documents in parallel, preserving input order.

    ``max_workers`` is accepted for API compatibility; parallel scheduling is
    handled by Rayon inside the Rust core, which already saturates all cores.
    """
    del max_workers  # Rayon owns the thread pool.
    _check_engine(engine)
    documents = list(documents)

    if engine == "fast":
        opts = _merge_options(options, margin, font_size)
        batch = _compile_batch_fast(documents, dict(assets) if assets is not None else None, opts)
        return [item.pdf for item in batch]

    # `full` and `auto` compile serially: Tectonic holds a global engine mutex.
    return [compile(doc, engine, assets, margin, font_size, options=options) for doc in documents]


def compile_files(
    paths: Iterable[str | Path],
    engine: Engine = "auto",
    *,
    assets: Mapping[str, bytes] | None = None,
    margin: str | None = None,
    font_size: str | None = None,
    options: CompileOptions | None = None,
) -> list[bytes]:
    """Compile many files in parallel, preserving input order."""
    return compile_batch(
        (Path(p).read_text(encoding="utf-8") for p in paths),
        engine,
        assets,
        margin=margin,
        font_size=font_size,
        options=options,
    )


def validate(
    latex: str,
    assets: Mapping[str, bytes] | None = None,
) -> dict[str, object]:
    """Dry-run pre-process and compile, returning structured diagnostics.

    Used by the MCP server and by agents that want to self-correct broken LaTeX
    without writing a PDF. Never writes to disk.
    """
    try:
        result = _compile_fast(latex, dict(assets) if assets is not None else None, None)
    except LaTeXSyntaxError as exc:
        return {
            "valid": False,
            "error": "syntax",
            "message": str(exc),
            "line": getattr(exc, "line", None),
            "column": getattr(exc, "column", None),
            "snippet": getattr(exc, "snippet", None),
        }
    except UnsupportedFeatureError as exc:
        return {
            "valid": False,
            "error": "unsupported",
            "message": str(exc),
            "feature": getattr(exc, "feature", None),
            "hint": getattr(exc, "hint", None),
        }
    except AssetNotFoundError as exc:
        return {"valid": False, "error": "asset", "message": str(exc)}
    except FerriTeXError as exc:
        return {"valid": False, "error": "compilation", "message": str(exc)}
    return {
        "valid": True,
        "page_count": result.page_count,
        "compile_time_ms": result.compile_time_ms,
        "warnings": list(result.warnings),
    }


def _merge_options(
    options: CompileOptions | None,
    margin: str | None,
    font_size: str | None,
) -> CompileOptions | None:
    if margin is None and font_size is None:
        return options
    return CompileOptions(
        margin=margin if margin is not None else getattr(options, "margin", None),
        font_size=font_size if font_size is not None else getattr(options, "font_size", None),
    )
