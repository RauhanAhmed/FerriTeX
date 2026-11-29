"""Tests for the optional full TeX engine (`ferritex[full]`).

Skipped automatically when the companion wheel is not installed, so the same
suite is meaningful in both the default and the `full` environments.
"""

from __future__ import annotations

import ferritex
import pytest


def _full_installed() -> bool:
    try:
        import ferritex_tectonic  # noqa: F401
    except ImportError:
        return False
    return True


FULL = pytest.mark.skipif(not _full_installed(), reason="ferritex[full] not installed")

pytestmark = pytest.mark.full_engine

TIKZ = r"""
\documentclass{article}
\usepackage{tikz}
\begin{document}
\section{Diagram}
Before the figure.
\begin{tikzpicture}
  \draw[thick, ->] (0,0) -- (2,0);
  \draw (1,1) circle (0.4);
\end{tikzpicture}
After the figure.
\end{document}
"""

MINIMAL = r"\documentclass{article}\begin{document}Full engine text\end{document}"


@FULL
def test_full_engine_compiles_tikz() -> None:
    result = ferritex.compile_detailed(TIKZ, engine="full")
    assert result.engine_used == "full"
    assert result.pdf.startswith(b"%PDF-")
    assert result.page_count >= 1


@FULL
def test_auto_routes_tikz_to_full() -> None:
    result = ferritex.compile_detailed(TIKZ, engine="auto")
    assert result.engine_used == "full"
    assert result.pdf.startswith(b"%PDF-")
    # The fallback reason is recorded for observability.
    assert any("fast engine declined" in w for w in result.warnings)


@FULL
def test_auto_keeps_supported_documents_on_fast() -> None:
    result = ferritex.compile_detailed(MINIMAL, engine="auto")
    assert result.engine_used == "fast"


@FULL
def test_fast_still_rejects_tikz() -> None:
    with pytest.raises(ferritex.UnsupportedFeatureError):
        ferritex.compile(TIKZ, engine="fast")


@FULL
def test_full_engine_is_deterministic() -> None:
    a = ferritex.compile(MINIMAL, engine="full")
    b = ferritex.compile(MINIMAL, engine="full")
    assert a == b


@FULL
def test_full_engine_output_is_parseable() -> None:
    import io

    from pypdf import PdfReader

    result = ferritex.compile_detailed(MINIMAL, engine="full")
    reader = PdfReader(io.BytesIO(result.pdf))
    assert len(reader.pages) == result.page_count
    assert "Full engine text" in (reader.pages[0].extract_text() or "")
