"""FerriTeX MCP server package."""

from __future__ import annotations

from .server import compile_latex_to_pdf, mcp, validate_latex

__all__ = ["compile_latex_to_pdf", "main", "mcp", "validate_latex"]


def main() -> None:
    """Start the MCP server over stdio."""
    from .server import main as run

    run()
