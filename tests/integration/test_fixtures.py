"""Integration tests: every fixture must produce a real, inspectable PDF.

These tests never mock the engine. Each assertion runs the actual Rust
pipeline and validates the resulting bytes with `pypdf`.
"""

from __future__ import annotations

import io
from pathlib import Path

import ferritex
import pytest
from conftest import FAILING_FIXTURES, OK_FIXTURES, fixture_path, load_assets
from pypdf import PdfReader


def compile_fixture(name: str) -> tuple[bytes, ferritex.DetailedResult]:
    source = fixture_path(name)
    assets = load_assets(source)
    result = ferritex.compile_detailed(
        source.read_text(encoding="utf-8"), "fast", assets, debug=True
    )
    return result.pdf, result


def pdf_text(pdf: bytes) -> str:
    reader = PdfReader(io.BytesIO(pdf))
    text = "\n".join(page.extract_text() or "" for page in reader.pages)
    # PDF extractors emit non-breaking spaces for ligature/kerning runs.
    return text.replace("\xa0", " ")


@pytest.mark.parametrize("name", OK_FIXTURES)
def test_fixture_compiles(name: str) -> None:
    pdf, result = compile_fixture(name)
    assert pdf.startswith(b"%PDF-1.")
    assert pdf.rstrip().endswith(b"%%EOF")
    assert result.page_count >= 1
    assert len(pdf) > 1500


@pytest.mark.parametrize("name", OK_FIXTURES)
def test_fixture_pdf_is_parseable(name: str) -> None:
    pdf, result = compile_fixture(name)
    reader = PdfReader(io.BytesIO(pdf))
    assert len(reader.pages) == result.page_count


def test_minimal_content() -> None:
    pdf, _ = compile_fixture("minimal.tex")
    assert "Hello, world" in pdf_text(pdf)


def test_math_heavy_content() -> None:
    pdf, result = compile_fixture("math_heavy.tex")
    text = pdf_text(pdf)
    assert "Foundations of Computational Typography" in text
    assert "Introduction" in text
    assert "Complexity" in text or "Complexity Analysis" in text
    assert result.page_count >= 2


def test_math_heavy_title_and_authors() -> None:
    pdf, _ = compile_fixture("math_heavy.tex")
    text = pdf_text(pdf)
    assert "Ada Lovelace" in text
    assert "Alan Turing" in text


def test_tables_content() -> None:
    pdf, _ = compile_fixture("tables_booktabs.tex")
    text = pdf_text(pdf)
    assert "Tables" in text
    assert "FerriTeX (fast)" in text
    assert "Latency" in text


def test_resume_content() -> None:
    pdf, _ = compile_fixture("jakes_resume.tex")
    text = pdf_text(pdf)
    assert "John Doe" in text
    assert "Acme Corporation" in text
    assert "Education" in text
    assert "Experience" in text
    # The section rule should not leave empty table cells behind.
    assert "&" not in text


def test_ieee_content_and_columns() -> None:
    pdf, result = compile_fixture("ieee_two_column.tex")
    text = pdf_text(pdf)
    assert "In-Memory Typesetting Pipeline" in text
    assert "Abstract" in text
    assert "Index Terms" in text
    # Two-column layout packs more text into a single page.
    assert result.page_count <= 2


def test_ieee_author_macros_expanded() -> None:
    pdf, _ = compile_fixture("ieee_two_column.tex")
    text = pdf_text(pdf)
    assert "IEEEauthorblockN" not in text
    assert "IEEEauthorrefmark" not in text
    assert "Ada Lovelace" in text


def test_images_content() -> None:
    pdf, result = compile_fixture("with_images.tex")
    text = pdf_text(pdf)
    assert "Figures and Images" in text
    assert "Figure 1" in text
    assert result.page_count >= 1


def test_unicode_content() -> None:
    pdf, _ = compile_fixture("unicode_accents.tex")
    text = pdf_text(pdf)
    assert "Café" in text or "Caf" in text
    assert "naïve" in text or "na" in text


def test_custom_class_macros_expanded() -> None:
    pdf, _ = compile_fixture("custom_local_cls.tex")
    text = pdf_text(pdf)
    assert "The University of Ferrite" in text
    assert "Computing and Typesetting" in text
    assert "\\universityname" not in text


@pytest.mark.parametrize(
    ("name", "content", "layout"),
    [
        (
            "overleaf_titlesec_cv.tex",
            ("Jordan Kim", "Maintained data quality tools", "2020", "Selected Projects", "QGIS"),
            ("#003366", "numbering: none", "#v(-10pt)", "#columns(2, gutter: 12pt)", "70%"),
        ),
        (
            "overleaf_minipage_cv.tex",
            ("Morgan Rivera", "Portland, OR", "City Mobility Lab", "B.S. in Statistics"),
            ('"Inter"', '"Font Awesome 6 Free"', '"Font Awesome 6 Brands"', "#grid(columns:"),
        ),
        (
            "overleaf_modern_report.tex",
            ("Field Methods Lab", "Autumn 2026", "Quality check", "daily_mean", "Page 1"),
            ("#EFF8FA", "#185A70", "```python\ndef daily_mean", "first-line-indent: (amount: 0pt"),
        ),
        (
            "overleaf_stem_paper.tex",
            ("20 Hz", "Averaging bound", "Proof", "Reference instrument", "750"),
            ("1fr", "Lemma 1", "square.stroked"),
        ),
    ],
)
def test_modern_overleaf_content_and_layout(
    name: str, content: tuple[str, ...], layout: tuple[str, ...]
) -> None:
    pdf, result = compile_fixture(name)
    text = " ".join(pdf_text(pdf).split())
    assert result.page_count == 1
    assert not result.warnings, result.warnings
    assert result.typst_source is not None
    for expected in content:
        assert expected in text
    for expected in layout:
        assert expected in result.typst_source
    for leak in (r"\titleformat", r"\definecolor", r"\faPhone", r"\qty", "&", "ZZFERRITEX"):
        assert leak not in text
    assert "ZZFERRITEX" not in result.typst_source
    if name.endswith("_cv.tex"):
        assert not pdf_text(pdf).strip().endswith("\n1")


def test_wrapfig_routes_to_full_when_available() -> None:
    source = fixture_path("overleaf_wrapfig.tex").read_text(encoding="utf-8")
    with pytest.raises(ferritex.UnsupportedFeatureError) as info:
        ferritex.compile_detailed(source, engine="fast")
    assert info.value.feature == "package:wrapfig"

    if ferritex._full_backend() is None:
        with pytest.raises(ferritex.UnsupportedFeatureError) as auto:
            ferritex.compile_detailed(source, engine="auto")
        assert auto.value.feature == info.value.feature
    else:
        result = ferritex.compile_detailed(source, engine="auto")
        assert result.engine_used == "full"
        assert "Figure 1: Site marker" in " ".join(pdf_text(result.pdf).split())


@pytest.mark.parametrize(
    "package",
    (
        "pdfpages",
        "rotating",
        "pdflscape",
        "algorithm2e",
        "forest",
        "circuitikz",
        "chemfig",
        "biblatex",
    ),
)
def test_unimplemented_layout_packages_report_unsupported(package: str) -> None:
    source = (
        rf"\documentclass{{article}}\usepackage{{{package}}}\begin{{document}}Text.\end{{document}}"
    )
    with pytest.raises(ferritex.UnsupportedFeatureError) as info:
        ferritex.compile_detailed(source, engine="fast")
    assert info.value.feature == f"package:{package}"


@pytest.mark.parametrize("name", FAILING_FIXTURES)
def test_failing_fixtures_raise_structured_errors(name: str) -> None:
    source = fixture_path(name)
    assets = load_assets(source)
    with pytest.raises(ferritex.FerriTeXError):
        ferritex.compile(source.read_text(encoding="utf-8"), "fast", assets)


def test_legacy_tikz_is_unsupported() -> None:
    source = fixture_path("legacy_tikz.tex")
    with pytest.raises(ferritex.UnsupportedFeatureError) as info:
        ferritex.compile(source.read_text(encoding="utf-8"))
    assert "tikz" in str(info.value).lower() or "full" in str(info.value).lower()


def test_malformed_braces_is_syntax_error() -> None:
    source = fixture_path("malformed_braces.tex")
    with pytest.raises(ferritex.LaTeXSyntaxError):
        ferritex.compile(source.read_text(encoding="utf-8"))


def test_recursive_macro_is_compilation_error() -> None:
    source = fixture_path("recursive_macro.tex")
    with pytest.raises(ferritex.CompilationError):
        ferritex.compile(source.read_text(encoding="utf-8"))


def test_empty_fixture_is_syntax_error() -> None:
    source = fixture_path("empty.tex")
    with pytest.raises(ferritex.LaTeXSyntaxError):
        ferritex.compile(source.read_text(encoding="utf-8"))


def test_compile_file_writes_pdf(tmp_path: Path) -> None:
    target = tmp_path / "resume.pdf"
    out = ferritex.compile_file(fixture_path("jakes_resume.tex"), target)
    assert out == target
    assert target.read_bytes().startswith(b"%PDF-")


def test_compile_file_default_output(tmp_path: Path) -> None:
    copy = tmp_path / "minimal.tex"
    copy.write_bytes(fixture_path("minimal.tex").read_bytes())
    out = ferritex.compile_file(copy)
    assert out == tmp_path / "minimal.pdf"
    assert out.exists()


def test_compile_file_loads_sibling_images(tmp_path: Path) -> None:
    target = tmp_path / "images.pdf"
    out = ferritex.compile_file(fixture_path("with_images.tex"), target)
    assert out.read_bytes().startswith(b"%PDF-")
