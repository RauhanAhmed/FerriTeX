"""Regression tests for issues identified during the release-readiness audit."""

import io
from collections import UserDict
from pathlib import Path

import ferritex
import pytest
from ferritex.cli import main
from pypdf import PdfReader

DOC = r"\documentclass{article}\begin{document}Hello\end{document}"


def test_mapping_assets_are_accepted() -> None:
    assert ferritex.compile(DOC, assets=UserDict()).startswith(b"%PDF-")
    assert ferritex.compile_batch([DOC], assets=UserDict())[0].startswith(b"%PDF-")
    assert ferritex.validate(DOC, assets=UserDict())["valid"] is True


def test_ambiguous_asset_keys_are_rejected() -> None:
    with pytest.raises(ferritex.FerriTeXError):
        ferritex.compile(DOC, assets={"a.png": b"a", "./a.png": b"b"})


def test_windows_absolute_asset_key_is_rejected() -> None:
    with pytest.raises(ferritex.AssetNotFoundError):
        ferritex.compile(DOC, assets={r"C:\secret": b"x"})


def test_unsupported_primitive_in_include_is_rejected() -> None:
    source = r"\documentclass{article}\begin{document}\input{chapter}\end{document}"
    with pytest.raises(ferritex.UnsupportedFeatureError):
        ferritex.compile(source, assets={"chapter.tex": rb"\catcode`x=1"})


def test_full_options_are_not_silently_ignored() -> None:
    with pytest.raises(ValueError, match="not supported"):
        ferritex.compile(DOC, engine="full", margin="1in")


def test_compile_file_only_reads_referenced_assets(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    source = tmp_path / "main.tex"
    source.write_text("% \\input{.env}\n" + DOC, encoding="utf-8")
    (tmp_path / ".env").write_bytes(b"SECRET")
    hidden = tmp_path / ".git"
    hidden.mkdir()
    (hidden / "config").write_bytes(b"SECRET")
    original_open = Path.open

    def guarded_open(path, *args, **kwargs):
        assert path not in {tmp_path / ".env", hidden / "config"}
        return original_open(path, *args, **kwargs)

    monkeypatch.setattr(Path, "open", guarded_open)
    output = ferritex.compile_file(source)
    assert output.exists()
    assert main(["compile", str(source), "--engine", "fast"]) == 0


def test_compile_file_rejects_external_symlink_asset(tmp_path: Path) -> None:
    source = tmp_path / "main.tex"
    source.write_text(
        r"\documentclass{article}\begin{document}\includegraphics{secret.png}\end{document}",
        encoding="utf-8",
    )
    outside = tmp_path.parent / "ferritex-secret.png"
    outside.write_bytes(b"not an image")
    link = tmp_path / "secret.png"
    try:
        link.symlink_to(outside)
    except OSError:
        pytest.skip("symlinks unavailable")
    with pytest.raises(ValueError, match="symlink"):
        ferritex.compile_file(source)


def test_compile_file_loads_referenced_image_class_and_input(tmp_path: Path) -> None:
    source = tmp_path / "main.tex"
    source.write_text(
        r"\documentclass{custom}\begin{document}\input{chapter}\includegraphics{plot}\end{document}",
        encoding="utf-8",
    )
    (tmp_path / "custom.cls").write_text(
        r"\newcommand{\projectname}{Referenced class}", encoding="utf-8"
    )
    (tmp_path / "chapter.tex").write_text(r"\input{detail}", encoding="utf-8")
    (tmp_path / "detail.tex").write_text(r"Referenced chapter. \projectname{}.", encoding="utf-8")
    # The fixture image is a valid PNG and is small enough for this test.
    fixture = Path(__file__).parents[1] / "fixtures" / "figures" / "plot.png"
    (tmp_path / "plot.png").write_bytes(fixture.read_bytes())
    output = ferritex.compile_file(source, engine="fast")
    pdf = output.read_bytes()
    assert pdf.startswith(b"%PDF-")
    text = PdfReader(io.BytesIO(pdf)).pages[0].extract_text()
    assert "Referenced chapter" in text
    assert "Referenced class" in text

    with pytest.raises(ferritex.UnsupportedFeatureError):
        ferritex.compile_file(source, engine="fast", include_sibling_assets=False)
