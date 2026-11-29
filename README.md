<div align="center">
  <img src="https://raw.githubusercontent.com/RauhanAhmed/FerriTeX/main/docs/assets/ferritex-logo.png" alt="FerriTeX" width="640">

  <h1>FerriTeX</h1>
  <p><strong>Turn LaTeX into PDF bytes. Leave TeX Live out of the deployment.</strong></p>
  <p>Created by <a href="https://rauhanahmed.in">Rauhan Ahmed Siddiqui</a> · <a href="https://github.com/RauhanAhmed">GitHub</a></p>
</div>

[![CI](https://github.com/RauhanAhmed/FerriTeX/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/RauhanAhmed/FerriTeX/actions/workflows/ci.yml)
[![Wheel builds](https://github.com/RauhanAhmed/FerriTeX/actions/workflows/release.yml/badge.svg)](https://github.com/RauhanAhmed/FerriTeX/actions/workflows/release.yml)
[![Python 3.10+](https://img.shields.io/badge/Python-3.10%2B-3776AB)](#install)
[![MIT](https://img.shields.io/badge/license-MIT-0E7C61)](LICENSE)

Your notebook, CI job, or agent already has the LaTeX. It shouldn't need a
system-wide typesetting installation just to render a résumé, a report, or an
equation-rich handout. FerriTeX gives Python and Rust an in-process PDF pipeline,
with a CLI for files and an MCP server for agent workflows.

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

The fast path covers common constructs such as sections, lists, equations,
booktabs tables, image inclusion, and simple class macros. The
[fixture gallery](tests/fixtures) includes Jake-style résumés and IEEE-style
papers. These renderings are not a promise of pixel parity with `pdflatex`;
not every unsupported construct is detected. For submission-critical documents,
check the rendered output against your target engine.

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

## Benchmarks

On a six-core Intel Core i7-9750H Mac running macOS 26.2 and CPython 3.13.7,
FerriTeX's release-mode fast engine rendered a one-page technical report in
**9.4 ms median** and compiled a **100-document batch in 0.70 s**.

| Workload | Median | p95 | Batch throughput |
| --- | ---: | ---: | ---: |
| One-page report with prose, an equation, and a table | 9.4 ms | 18.6 ms | — |
| 100 generated academic reports, compiled one at a time | 13.4 ms | 22.2 ms | — |
| The same 100 reports through `compile_batch` | — | — | 144 docs/s |

The single-document timings come from a warm process: 250 runs for the short
report and five passes over the generated corpus. Batch throughput is from one
timed batch, with about 171 MiB of peak RSS for the Python benchmark process up
to that point. These are local measurements, not cold-start or cross-engine
results. `pdflatex` was not installed for this batch run.

```bash
python benchmarks/bench_compile.py --docs 100 --repeat 5 --no-pdflatex
cargo bench -p ferritex-core
```

### Same report, four engine configurations

In a separate run on the same machine, FerriTeX fast had **about 130× lower
median latency than the two-pass `pdflatex` workflow** on this one-page report.

| Engine | Median | p95 |
| --- | ---: | ---: |
| FerriTeX fast (in process) | 4.10 ms | 4.94 ms |
| `pdflatex` (TeX Live 2026, two CLI passes) | 532.87 ms | 606.56 ms |
| Tectonic 0.16.9 CLI (cached bundle) | 4,295.00 ms | 6,046.23 ms |
| FerriTeX full (embedded Tectonic 0.17, warm cache) | 1,193.91 ms | 1,421.46 ms |

Each row is 20 timed runs after warm-up on the same LaTeX source. The report
contains a table cross-reference, so `pdflatex` runs twice to resolve it.
CLI timings include process startup and PDF writes; the embedded timings cover
the Python call through PDF bytes. All outputs had one page, contained the
expected headings and caption, and had no visible unresolved reference marker.
This is a workflow comparison, not a claim of identical layout, engine-only
speed, or a universal speedup. The two Tectonic rows use different versions.

```bash
python benchmarks/compare_engines.py --samples 20 --full
```

See [the comparison script](benchmarks/compare_engines.py) for dependencies and
cache preparation. Omit `--full` if the companion is not installed.

### Memory and distribution size

Measured on the same Intel Mac using the same one-page report. Peak RSS is the
median of three fresh-process peaks from macOS `/usr/bin/time -l` (warmed TeX
caches). Python rows include the interpreter; the `pdflatex` row uses the larger
peak of its two sequential passes, not the sum.

| Engine | Peak RSS | Distribution size on Intel macOS |
| --- | ---: | --- |
| FerriTeX fast | 31.2 MiB | 17.46 MiB wheel; 36.96 MiB unpacked payload |
| FerriTeX full | 204.3 MiB | 37.40 MiB for both wheels; 85.68 MiB unpacked payload, plus bundle/cache |
| `pdflatex` (TinyTeX-1 / TeX Live 2026) | 22.4 MiB | 5.13 MiB executable; about 235 MiB for the installed TinyTeX-1 tree |
| Tectonic CLI 0.16.9 | 192.9 MiB | 16.06 MiB executable, excluding shared libraries and bundle/cache |

The FerriTeX companion wheel accounts for 19.94 MiB of the combined download
and includes its bundled native libraries. Wheel sizes exclude Python and vary
by platform. A bare executable is not an install-size equivalent. The 171 MiB
above is for the separate batch benchmark process, not a single compile.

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
