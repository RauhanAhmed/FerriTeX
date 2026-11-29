# Working on FerriTeX

- Read [CONTRIBUTING.md](CONTRIBUTING.md) and the nearest `AGENTS.md` before editing.
- `crates/ferritex-core` owns rendering; `crates/ferritex-py` owns the native
  bridge; `python/ferritex` owns the Python API and CLI. The optional TeX engine
  and MCP server have separate packages.
- Keep the fast engine in memory. Keep fallback, I/O and sandbox limitations
  explicit. No silent loss of content or diagnostics to make a document pass.
- Add targeted regressions. Don't weaken coverage, reset user changes, or
  regenerate visual goldens without reviewing an intended rendering change.
- Run the relevant checks in CONTRIBUTING.md. Report skipped and unverified
  checks as such. Do not publish artifacts, tag, or push without authorization.
