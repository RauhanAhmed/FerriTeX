<div align="center">
  <img src="https://raw.githubusercontent.com/RauhanAhmed/FerriTeX/main/docs/assets/ferritex-logo.png" alt="FerriTeX" width="640">

  <p><strong>Turn LaTeX into PDF bytes. Leave TeX Live out of the deployment.</strong></p>
  <p>Created by <a href="https://rauhanahmed.in">Rauhan Ahmed Siddiqui</a> · <a href="https://github.com/RauhanAhmed">GitHub</a></p>
</div>

<p align="center">
  <a href="https://github.com/RauhanAhmed/FerriTeX/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/RauhanAhmed/FerriTeX/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/RauhanAhmed/FerriTeX/actions/workflows/release.yml"><img alt="Wheel builds" src="https://github.com/RauhanAhmed/FerriTeX/actions/workflows/release.yml/badge.svg"></a>
  <a href="https://pypi.org/project/ferritex/"><img alt="PyPI" src="https://img.shields.io/pypi/v/ferritex"></a>
  <a href="https://github.com/RauhanAhmed/FerriTeX#install"><img alt="Python 3.10+" src="https://img.shields.io/badge/Python-3.10%2B-3776AB"></a>
  <a href="https://github.com/RauhanAhmed/FerriTeX/blob/main/LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-0E7C61"></a>
  <a href="https://m8ven.ai/mcp/rauhanahmed-ferritex-237uq4?s=readme"><img alt="M8ven Score" src="https://m8ven.ai/badge/mcp/rauhanahmed-ferritex-237uq4?v=4f3287424c9f48f726be0f1989af2ec8"></a>
</p>

Your notebook, CI job, or agent already has the LaTeX. It shouldn't need a
system-wide typesetting installation just to render a résumé, a report, or an
equation-rich handout. FerriTeX gives Python and Rust an in-process PDF pipeline,
with a CLI for files and an MCP server for agent workflows.

<p align="center">
  <img src="https://raw.githubusercontent.com/RauhanAhmed/FerriTeX/main/docs/assets/demo-batch.gif" alt="50-report batch on an Intel Mac: FerriTeX 0.10 seconds, six-worker pdfLaTeX 3.30 seconds, sequential pdfLaTeX 14.91 seconds" width="960">
</p>

<p align="center">
  <sub>Same 50 generated reports, median of three warm runs on an Intel i7-9750H Mac. This compares workflows, not identical layouts. <a href="https://github.com/RauhanAhmed/FerriTeX/tree/main/benchmarks#reproduce-the-readme-demo">Method and reproduction</a>.</sub>
</p>

## LaTeX in. PDF out.

```python
from pathlib import Path

import ferritex

pdf = ferritex.compile(r"""
\documentclass{article}
\begin{document}
\section{Results}
The model predicts $E = mc^2$.
\end{document}
""")
Path("report.pdf").write_bytes(pdf)
```

`compile()` returns bytes; Python writes the file only if you ask it to. The
fast engine converts a supported LaTeX subset through [Tylax](https://crates.io/crates/tylax)
and [Typst](https://typst.app/), using embedded New Computer Modern fonts. It
does not start a TeX executable, write scratch files, or fetch packages.

## Install

The Python packages require CPython 3.10+. Check [Releases](https://github.com/RauhanAhmed/FerriTeX/releases)
and the wheel workflow for platform availability. To build from this checkout:

```bash
python -m pip install .
```

Once published, use `pip install ferritex` for the default engine,
`pip install "ferritex[full]"` for the optional companion, or
`pip install ferritex-mcp` for the MCP server. Source builds require Rust;
prebuilt wheels do not. See [CONTRIBUTING.md](CONTRIBUTING.md) for the native
dependencies needed to build the companion from source.

## Pick the engine that fits the document

| Engine | Use it for | What to expect |
| --- | --- | --- |
| `fast` | Reports, résumés, and papers using supported LaTeX | In-memory PDF bytes, embedded fonts, structured errors, and parallel batch rendering |
| `full` | Documents that rely on native TeX behavior, such as TikZ | Embedded [Tectonic](https://tectonic-typesetting.github.io/), no external TeX executable; uses disk and may fetch support files |
| `auto` | Workflows that explicitly allow fallback | Tries `fast` first and switches on a detected `UnsupportedFeatureError`, not on syntax failures |

The fast path covers common `titlesec` and `fancyhdr` settings, scoped colors,
side-by-side minipages, `multicols`, `tabularx`, compact lists, code listings,
theorem blocks, and common `siunitx` commands. It embeds Inter and Font Awesome
alongside New Computer Modern. The [fixture gallery](tests/fixtures) includes
résumés, reports, and papers that exercise these features.

Fast mode supports the two-column, single-switch form of `paracol`; independent
column streams and packages such as `wrapfig`, `pdfpages`, `algorithm2e`, and
`biblatex` need the full engine. Package support is not a promise of complete
TeX semantics or pixel parity, and not every unsupported construct is detected.
For submission-critical documents, check the rendered output against your
target engine.

If you can choose a new source format, Typst is a strong option in its own
right. If you need TeX package semantics, use a native TeX engine. FerriTeX
connects those options for teams that already have LaTeX and want a simple
Python API, a low-latency path for compatible documents, and a native fallback
they can opt into.

## Use it in your workflow

| Workflow | Start here |
| --- | --- |
| Render one file | `ferritex compile paper.tex -o paper.pdf --engine fast` |
| Render multiple files | `ferritex batch chapter1.tex chapter2.tex --outdir build` |
| Get warnings and engine provenance | `ferritex.compile_detailed(source, engine="fast")` |
| Render in parallel from Python | `ferritex.compile_batch([source_a, source_b])` |
| Diagnose a document without writing a PDF | `ferritex.validate(source)` |
| Connect an agent | [MCP setup and tools](packages/ferritex-mcp/README.md) |
| Embed in Rust | [`ferritex-core`](crates/ferritex-core/src/lib.rs) |

For in-memory images and includes, pass a byte map such as
`assets={"figures/chart.png": chart_bytes}`. `compile_file` and `ferritex compile`
discover directly referenced local assets under the source directory, reject
symlinks and out-of-root paths, and enforce a 50 MiB discovery budget. Use
`include_sibling_assets=False` or `--no-sibling-assets` to disable discovery.

## Safe deployment

The fast renderer's in-memory asset world is **not a process sandbox**. Isolate
untrusted work with CPU, memory, and time limits. With MCP, set
`FERRITEX_MCP_OUTPUT_DIR` to a dedicated output directory, use trusted clients,
and restrict filesystem permissions. See [SECURITY.md](SECURITY.md).

## Contribute

Have a résumé template or report that doesn't render as expected? Open an
[issue](https://github.com/RauhanAhmed/FerriTeX/issues) with a minimal `.tex`
example and the engine you used. If you can share the expected output, include
it. See [CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md).

FerriTeX code is [MIT-licensed](LICENSE). Bundled fonts and dependencies retain
their own terms; see the [font notices](crates/ferritex-core/assets/fonts/NOTICE.md).
