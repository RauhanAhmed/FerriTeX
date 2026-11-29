"""Unit tests for the public Python API surface."""

from __future__ import annotations

import ferritex
import pytest

MINIMAL = r"""
\documentclass{article}
\begin{document}
Hello, world.
\end{document}
"""


def test_compile_returns_pdf_bytes() -> None:
    pdf = ferritex.compile(MINIMAL)
    assert isinstance(pdf, bytes)
    assert pdf.startswith(b"%PDF-1.")
    assert pdf.rstrip().endswith(b"%%EOF")


def test_compile_detailed_reports_engine_and_pages() -> None:
    result = ferritex.compile_detailed(MINIMAL, debug=True)
    assert result.engine_used == "fast"
    assert result.page_count >= 1
    assert result.compile_time_ms > 0
    assert result.typst_source is not None
    assert "Hello" in result.typst_source


def test_compile_detailed_debug_false_omits_source() -> None:
    result = ferritex.compile_detailed(MINIMAL)
    assert result.typst_source is None


def test_margin_and_font_size_overrides() -> None:
    result = ferritex.compile_detailed(MINIMAL, margin="2cm", font_size="12pt", debug=True)
    assert result.typst_source is not None
    assert "2cm" in result.typst_source
    assert "12pt" in result.typst_source


def test_invalid_engine_rejected() -> None:
    with pytest.raises(ValueError):
        ferritex.compile(MINIMAL, engine="quantum")  # type: ignore[arg-type]


def _full_installed() -> bool:
    try:
        import ferritex_tectonic  # noqa: F401
    except ImportError:
        return False
    return True


def test_full_engine_absent_or_installed() -> None:
    if _full_installed():
        pdf = ferritex.compile(MINIMAL, engine="full")
        assert pdf.startswith(b"%PDF-")
    else:
        with pytest.raises(ImportError):
            ferritex.compile(MINIMAL, engine="full")


def test_full_engine_error_is_ferritex_error() -> None:
    if _full_installed():
        pytest.skip("full engine is installed; failure path not exercised")
    with pytest.raises(ferritex.FerriTeXError):
        ferritex.compile(MINIMAL, engine="full")


def test_auto_engine_succeeds_on_supported_input() -> None:
    result = ferritex.compile_detailed(MINIMAL, engine="auto")
    assert result.engine_used == "fast"


def test_auto_engine_raises_unsupported_when_full_missing(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(ferritex, "_full_backend", lambda: None)
    tikz = (
        r"\documentclass{article}\begin{document}\begin{tikzpicture}\end{tikzpicture}\end{document}"
    )
    with pytest.raises(ferritex.UnsupportedFeatureError) as info:
        ferritex.compile(tikz, engine="auto")
    assert info.value.feature
    assert info.value.hint
    if hasattr(BaseException, "add_note"):
        assert any("ferritex[full]" in note for note in info.value.__notes__)
    else:
        assert "ferritex[full]" in str(info.value)


def test_syntax_error_carries_position() -> None:
    with pytest.raises(ferritex.LaTeXSyntaxError) as info:
        ferritex.compile(r"\documentclass{article}\begin{document}\textbf{x\end{document}")
    assert "line" in str(info.value).lower()


def test_empty_input_raises_syntax_error() -> None:
    with pytest.raises(ferritex.LaTeXSyntaxError):
        ferritex.compile("   \n\t  ")


def test_asset_not_found_error() -> None:
    source = r"\documentclass{article}\begin{document}\includegraphics{gone.png}\end{document}"
    with pytest.raises(ferritex.AssetNotFoundError):
        ferritex.compile(source)


def test_path_traversal_rejected() -> None:
    source = r"\documentclass{article}\begin{document}\includegraphics{../secret.png}\end{document}"
    with pytest.raises(ferritex.AssetNotFoundError):
        ferritex.compile(source, assets={"../../etc/passwd": b"x"})


def test_compile_options_object() -> None:
    options = ferritex.CompileOptions(margin="1in", font_size="11pt")
    assert options.margin == "1in"
    assert options.font_size == "11pt"
    pdf = ferritex.compile(MINIMAL, options=options)
    assert pdf.startswith(b"%PDF-")


def test_compile_options_repr() -> None:
    options = ferritex.CompileOptions(margin="1in")
    assert "margin" in repr(options)


def test_validate_ok() -> None:
    report = ferritex.validate(MINIMAL)
    assert report["valid"] is True
    assert report["page_count"] >= 1


def test_validate_reports_syntax_error() -> None:
    report = ferritex.validate(r"\documentclass{article}\begin{document}\frac{1}{2")
    assert report["valid"] is False
    assert report["error"] == "syntax"


def test_validate_reports_unsupported() -> None:
    report = ferritex.validate(
        r"\documentclass{article}\begin{document}\begin{tikzpicture}\end{tikzpicture}\end{document}"
    )
    assert report["valid"] is False
    assert report["error"] == "unsupported"


def test_version_is_semver() -> None:
    parts = ferritex.__version__.split(".")
    assert len(parts) == 3
    assert all(part.isdigit() for part in parts)


def test_exception_hierarchy() -> None:
    for exc in (
        ferritex.LaTeXSyntaxError,
        ferritex.UnsupportedFeatureError,
        ferritex.AssetNotFoundError,
        ferritex.CompilationError,
    ):
        assert issubclass(exc, ferritex.FerriTeXError)
    assert issubclass(ferritex.FullEngineNotInstalledError, ImportError)


def test_compile_result_save(tmp_path) -> None:
    result = ferritex.compile_detailed(MINIMAL)
    # `DetailedResult` is a dataclass; the native result exposes save().
    native = ferritex._compile_fast(MINIMAL, None, None)
    target = tmp_path / "out.pdf"
    written = native.save(str(target))
    assert written == len(native.pdf)
    assert target.read_bytes().startswith(b"%PDF-")
    assert result.pdf.startswith(b"%PDF-")
