"""Tests for the command-line interface."""

from __future__ import annotations

from pathlib import Path

import pytest
from ferritex.cli import main


def test_compile_command(tmp_path: Path, fixtures_dir: Path) -> None:
    source = tmp_path / "doc.tex"
    source.write_text(
        r"\documentclass{article}\begin{document}CLI test\end{document}",
        encoding="utf-8",
    )
    out = tmp_path / "doc.pdf"
    assert main(["compile", str(source), "-o", str(out)]) == 0
    assert out.exists()
    assert out.read_bytes().startswith(b"%PDF-")


def test_compile_default_output_path(tmp_path: Path) -> None:
    source = tmp_path / "auto.tex"
    source.write_text(
        r"\documentclass{article}\begin{document}Auto output\end{document}",
        encoding="utf-8",
    )
    assert main(["compile", str(source)]) == 0
    assert (tmp_path / "auto.pdf").exists()


def test_compile_missing_input(tmp_path: Path) -> None:
    assert main(["compile", str(tmp_path / "nope.tex")]) == 2


def test_compile_syntax_error_returns_nonzero(tmp_path: Path) -> None:
    source = tmp_path / "bad.tex"
    source.write_text(
        r"\documentclass{article}\begin{document}\frac{1}{2",
        encoding="utf-8",
    )
    assert main(["compile", str(source)]) != 0


def test_compile_unsupported_returns_code_4(tmp_path: Path) -> None:
    source = tmp_path / "tikz.tex"
    source.write_text(
        r"\documentclass{article}\begin{document}\begin{tikzpicture}\end{tikzpicture}\end{document}",
        encoding="utf-8",
    )
    assert main(["compile", str(source), "--engine", "fast"]) == 4


def test_batch_command(tmp_path: Path) -> None:
    for name in ("a", "b"):
        (tmp_path / f"{name}.tex").write_text(
            r"\documentclass{article}\begin{document}X\end{document}",
            encoding="utf-8",
        )
    outdir = tmp_path / "build"
    assert (
        main(["batch", str(tmp_path / "a.tex"), str(tmp_path / "b.tex"), "--outdir", str(outdir)])
        == 0
    )
    assert (outdir / "a.pdf").exists()
    assert (outdir / "b.pdf").exists()


def test_validate_command(tmp_path: Path) -> None:
    source = tmp_path / "ok.tex"
    source.write_text(r"\documentclass{article}\begin{document}ok\end{document}", encoding="utf-8")
    assert main(["validate", str(source)]) == 0


def test_validate_command_bad(tmp_path: Path) -> None:
    source = tmp_path / "bad.tex"
    source.write_text(r"\documentclass{article}\begin{document}\frac{1}{2", encoding="utf-8")
    assert main(["validate", str(source)]) == 1


def test_version_command(capsys) -> None:
    assert main(["version"]) == 0
    captured = capsys.readouterr()
    assert "ferritex" in captured.out


def test_help_with_no_command(capsys) -> None:
    assert main([]) == 0
    assert "usage" in capsys.readouterr().out.lower()


def test_engine_flag_accepted(tmp_path: Path) -> None:
    source = tmp_path / "e.tex"
    source.write_text(r"\documentclass{article}\begin{document}x\end{document}", encoding="utf-8")
    assert main(["compile", str(source), "--engine", "fast"]) == 0


@pytest.mark.parametrize("flag", ["--margin", "--font-size"])
def test_layout_flags(tmp_path: Path, flag: str) -> None:
    source = tmp_path / "m.tex"
    source.write_text(r"\documentclass{article}\begin{document}x\end{document}", encoding="utf-8")
    value = "2cm" if flag == "--margin" else "12pt"
    assert main(["compile", str(source), flag, value]) == 0
