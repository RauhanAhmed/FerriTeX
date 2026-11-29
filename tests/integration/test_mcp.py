"""Smoke tests for the MCP server tools.

These exercise the tool functions directly, which is exactly what the MCP
transport calls. They verify the JSON contract an agent depends on.
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

MCP_SRC = Path(__file__).resolve().parents[2] / "packages" / "ferritex-mcp" / "src"
sys.path.insert(0, str(MCP_SRC))

pytest.importorskip("mcp")

from ferritex_mcp.server import compile_latex_to_pdf, validate_latex

MINIMAL = r"\documentclass{article}\begin{document}MCP test\end{document}"


def test_compile_tool_writes_pdf(tmp_path: Path) -> None:
    target = tmp_path / "out.pdf"
    payload = compile_latex_to_pdf(MINIMAL, str(target))
    assert payload["success"] is True
    assert payload["engine_used"] == "fast"
    assert payload["page_count"] >= 1
    assert payload["bytes"] > 1000
    assert target.read_bytes().startswith(b"%PDF-")


def test_compile_tool_creates_parent_directories(tmp_path: Path) -> None:
    target = tmp_path / "nested" / "deep" / "out.pdf"
    payload = compile_latex_to_pdf(MINIMAL, str(target))
    assert payload["success"] is True
    assert target.exists()


def test_compile_tool_reports_syntax_errors(tmp_path: Path) -> None:
    payload = compile_latex_to_pdf(
        r"\documentclass{article}\begin{document}\frac{1}{2", str(tmp_path / "bad.pdf")
    )
    assert payload["success"] is False
    assert payload["error"] == "syntax"
    assert payload["line"] is not None


def test_compile_tool_reports_unsupported(tmp_path: Path) -> None:
    payload = compile_latex_to_pdf(
        r"\documentclass{article}\begin{document}\begin{tikzpicture}\end{tikzpicture}\end{document}",
        str(tmp_path / "tikz.pdf"),
        engine="fast",
    )
    assert payload["success"] is False
    assert payload["error"] == "unsupported"


def test_compile_tool_engine_auto_falls_back_gracefully(tmp_path: Path) -> None:
    payload = compile_latex_to_pdf(MINIMAL, str(tmp_path / "auto.pdf"), engine="auto")
    assert payload["success"] is True
    assert payload["engine_used"] == "fast"


def test_validate_tool_ok() -> None:
    payload = validate_latex(MINIMAL)
    assert payload["valid"] is True
    assert payload["page_count"] >= 1


def test_validate_tool_reports_position() -> None:
    payload = validate_latex(r"\documentclass{article}\begin{document}\textbf{x\end{document}")
    assert payload["valid"] is False
    assert payload["error"] == "syntax"
    assert "message" in payload


def test_validate_never_writes_a_file(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.chdir(tmp_path)
    validate_latex(MINIMAL)
    assert list(tmp_path.iterdir()) == []


def test_output_root_rejects_escape(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    root = tmp_path / "output"
    monkeypatch.setenv("FERRITEX_MCP_OUTPUT_DIR", str(root))
    payload = compile_latex_to_pdf(MINIMAL, "../outside.pdf")
    assert payload["success"] is False
    assert payload["error"] == "invalid_path"
    assert not (tmp_path / "outside.pdf").exists()
    inside = compile_latex_to_pdf(MINIMAL, "nested/inside.pdf")
    assert inside["success"] is True
    assert (root / "nested" / "inside.pdf").read_bytes().startswith(b"%PDF-")


def test_tools_are_registered() -> None:
    import asyncio

    from ferritex_mcp.server import mcp

    tools = asyncio.run(mcp.list_tools())
    names = {tool.name for tool in tools}
    assert {"compile_latex_to_pdf", "validate_latex"} <= names
