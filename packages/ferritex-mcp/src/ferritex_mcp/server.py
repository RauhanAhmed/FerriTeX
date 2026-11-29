"""FerriTeX MCP server.

Exposes FerriTeX as two deterministic Model Context Protocol tools so an AI
agent can produce a PDF from LaTeX without a TeX toolchain, and can validate
LaTeX in a tight self-correction loop.

Run over stdio:

    ferritex-mcp
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import Any

import ferritex


def _output_target(output_path: str) -> Path:
    """Resolve output paths under the optional MCP output root."""
    requested = Path(output_path)
    configured = os.environ.get("FERRITEX_MCP_OUTPUT_DIR")
    if not configured:
        return requested
    root = Path(configured).expanduser().resolve()
    target = (root / requested).resolve() if not requested.is_absolute() else requested.resolve()
    if not target.is_relative_to(root) or target == root:
        raise ValueError("output_path must identify a file under FERRITEX_MCP_OUTPUT_DIR")
    return target


try:  # MCP SDK v2 (MCPServer) and v1 (FastMCP) expose the same decorator API.
    from mcp.server.mcpserver import MCPServer as _Server
except ImportError:  # pragma: no cover - older SDK
    from mcp.server.fastmcp import FastMCP as _Server  # type: ignore[no-redef]

SERVER_NAME = "ferritex"
SERVER_VERSION = ferritex.__version__

mcp = _Server(SERVER_NAME)


@mcp.tool()
def compile_latex_to_pdf(
    latex: str,
    output_path: str,
    engine: str = "auto",
    margin: str | None = None,
    font_size: str | None = None,
) -> dict[str, Any]:
    """Compile LaTeX source to a PDF file on disk.

    Args:
        latex: A complete LaTeX document, from ``\\documentclass`` to
            ``\\end{document}``.
        output_path: Where to write the PDF, e.g. ``./paper.pdf``.
        engine: ``"fast"``, ``"full"`` or ``"auto"`` (default). ``"auto"`` tries
            the in-memory fast engine and falls back to the full engine when it
            is installed.
        margin: Optional uniform margin override, e.g. ``"1in"``.
        font_size: Optional base font size override, e.g. ``"11pt"``.

    Returns:
        A JSON-serialisable payload with ``success``, ``output_path``,
        ``engine_used``, ``compile_time_ms``, ``page_count`` and ``warnings``.
        On failure, ``success`` is false and ``error`` describes the problem,
        including line and column for syntax errors.
    """
    try:
        target = _output_target(output_path)
    except (ValueError, OSError, RuntimeError) as exc:
        return {"success": False, "error": "invalid_path", "message": str(exc)}

    try:
        result = ferritex.compile_detailed(
            latex,
            engine,  # type: ignore[arg-type]
            margin=margin,
            font_size=font_size,
            debug=False,
        )
    except ferritex.LaTeXSyntaxError as exc:
        return {
            "success": False,
            "error": "syntax",
            "message": str(exc),
            "line": getattr(exc, "line", None),
            "column": getattr(exc, "column", None),
            "snippet": getattr(exc, "snippet", None),
        }
    except ferritex.UnsupportedFeatureError as exc:
        return {
            "success": False,
            "error": "unsupported",
            "message": str(exc),
            "feature": getattr(exc, "feature", None),
            "hint": getattr(exc, "hint", None),
        }
    except ferritex.FullEngineNotInstalledError as exc:
        return {"success": False, "error": "full_engine_missing", "message": str(exc)}
    except ferritex.AssetNotFoundError as exc:
        return {"success": False, "error": "asset", "message": str(exc)}
    except ferritex.FerriTeXError as exc:
        return {"success": False, "error": "compilation", "message": str(exc)}

    try:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(result.pdf)
    except (ValueError, OSError) as exc:
        return {"success": False, "error": "invalid_path", "message": str(exc)}

    return {
        "success": True,
        "output_path": str(target),
        "engine_used": result.engine_used,
        "compile_time_ms": round(result.compile_time_ms, 3),
        "page_count": result.page_count,
        "bytes": len(result.pdf),
        "warnings": list(result.warnings),
    }


@mcp.tool()
def validate_latex(latex: str) -> dict[str, Any]:
    """Check LaTeX without producing a PDF.

    Use this to diagnose a document before compiling, or to verify a fix. It
    never writes to disk and returns structured line/column diagnostics so an
    agent can self-correct in a tight loop.

    Args:
        latex: The LaTeX document to check.

    Returns:
        A JSON-serialisable payload. ``valid`` is true when the document would
        compile; otherwise ``error`` names the failure category and ``message``
        explains it, with ``line``, ``column``, ``snippet``, ``feature`` and
        ``hint`` where applicable.
    """
    return ferritex.validate(latex)


def main() -> None:
    """Entry point for the ``ferritex-mcp`` console script."""
    mcp.run(transport="stdio")


if __name__ == "__main__":
    main()
