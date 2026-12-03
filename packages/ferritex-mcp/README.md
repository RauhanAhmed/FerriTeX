# ferritex-mcp

<p align="center">
  <a href="https://pypi.org/project/ferritex-mcp/"><img alt="PyPI" src="https://img.shields.io/pypi/v/ferritex-mcp"></a>
  <a href="https://m8ven.ai/mcp/rauhanahmed-ferritex-237uq4?s=readme"><img alt="M8ven Score" src="https://m8ven.ai/badge/mcp/rauhanahmed-ferritex-237uq4?v=4f3287424c9f48f726be0f1989af2ec8"></a>
</p>

A [Model Context Protocol](https://modelcontextprotocol.io) server that exposes
[FerriTeX](https://github.com/RauhanAhmed/FerriTeX) to AI agents. An agent can turn LaTeX into a PDF
and validate LaTeX in a self-correction loop — without a TeX Live install and
without spawning subprocesses.

## Install

```bash
pip install ferritex-mcp
```

This pulls in `ferritex`, the in-memory LaTeX-to-PDF engine.

## Run

```bash
ferritex-mcp
```

Set `FERRITEX_MCP_OUTPUT_DIR` to a dedicated output directory. Relative
`output_path` values resolve under it; paths that resolve outside it return
`invalid_path`. If unset, paths are relative to the server's working directory
unless absolute. This is not a sandbox or an overwrite safeguard; use trusted
clients and restrict the server's filesystem permissions.

The server speaks MCP over stdio. Register it with your client, for example
Claude Desktop:

```json
{
  "mcpServers": {
    "ferritex": {
      "command": "ferritex-mcp"
    }
  }
}
```

## Tools

### `compile_latex_to_pdf`

Compiles a LaTeX document and writes the PDF to disk.

| Argument | Type | Description |
| --- | --- | --- |
| `latex` | string | A complete LaTeX document |
| `output_path` | string | Where to write the PDF |
| `engine` | string | `"fast"`, `"full"`, or `"auto"` (default) |
| `margin` | string? | Uniform margin override, e.g. `"1in"` |
| `font_size` | string? | Base font size override, e.g. `"11pt"` |

Returns:

```json
{
  "success": true,
  "output_path": "paper.pdf",
  "engine_used": "fast",
  "compile_time_ms": 6.2,
  "page_count": 2,
  "bytes": 18234,
  "warnings": []
}
```

On failure, `success` is `false` and `error` is one of `syntax`, `unsupported`,
`full_engine_missing`, `asset`, `compilation`, or `invalid_path`, with a human-readable message
and, for syntax errors, `line`, `column`, and `snippet`.

### `validate_latex`

Dry-run validation: no PDF is written. Returns structured diagnostics so an
agent can fix and retry.

```json
{
  "valid": false,
  "error": "syntax",
  "message": "unclosed brace `{` (line 3, column 45)",
  "line": 3,
  "column": 45,
  "snippet": "\\textbf{bold text"
}
```

## Why it matters

The fast engine lets agents validate and render supported documents without
starting a TeX executable on each revision. Validation checks fast-mode
compilation, not compatibility with every LaTeX package.

## License

MIT. See [LICENSE](LICENSE).
