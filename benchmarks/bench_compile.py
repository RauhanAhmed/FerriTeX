#!/usr/bin/env python3
"""FerriTeX benchmark suite.

Measures single-document latency (p50/p95), batch throughput, and peak RSS
against a reproducible corpus. If `pdflatex` is on PATH it is benchmarked too,
so the README table can be regenerated on any machine.

    python benchmarks/bench_compile.py
    python benchmarks/bench_compile.py --docs 100 --json results.json
    python benchmarks/bench_compile.py --no-pdflatex
"""

from __future__ import annotations

import argparse
import json
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path

import ferritex

CORPUS_SECTIONS = 4


def typical_document() -> str:
    """A short paper with math, a table, and prose."""
    return r"""\documentclass{article}
\usepackage{amsmath,amssymb,booktabs}
\title{A Short Technical Report}
\author{FerriTeX Benchmark Suite}
\begin{document}
\maketitle
\begin{abstract}
This document is shaped like a typical short paper: an abstract, two sections
of justified prose, an inline derivation, a display equation, and a table.
It is the workload the published latency figures describe.
\end{abstract}

\section{Introduction}
Line breaking under the Knuth--Plass model treats a paragraph as a sequence of
boxes separated by glue, minimising total demerits. For a text block of width
$w$ and boxes with natural widths $b_1, \dots, b_n$, the total demerits are
\begin{equation}
  D = \sum_{i=1}^{n} \left( \frac{w - \sum_{j \in L_i} b_j}{\sigma} \right)^{2},
\end{equation}
where $L_i$ is the set of boxes on line $i$ and $\sigma$ is the stretch.

\section{Results}
Table~\ref{tab:results} compares the engines on this workload.

\begin{table}[htbp]
\centering
\caption{Latency by engine.}
\label{tab:results}
\begin{tabular}{lrr}
\toprule
Engine & p50 (ms) & Pages \\
\midrule
FerriTeX (fast) & 5.2 & 1 \\
pdflatex & 240.9 & 1 \\
\bottomrule
\end{tabular}
\end{table}

The in-memory pipeline removes the process spawn, the disk round-trip, and the
font cache warm-up that dominate a cold \texttt{pdflatex} invocation.
\end{document}
"""


def academic_document(index: int) -> str:
    """A reproducible multi-page academic document."""
    sections = "\n".join(
        f"""
\\section{{Analysis {n}}}
This section studies the behaviour of algorithm {index} on input class {n}.
We consider a sequence $x_1, \\dots, x_m$ and define the functional
\\begin{{equation}}
  \\mathcal{{L}}(x) = \\sum_{{i=1}}^{{m}} \\alpha_i \\left\\lVert x_i - \\mu \\right\\rVert^2
  + \\lambda \\int_0^1 \\phi(t)\\,dt,
\\end{{equation}}
where $\\alpha_i \\geq 0$ are weights and $\\lambda$ is a regularisation term.

\\begin{{table}}[htbp]
\\centering
\\begin{{tabular}}{{lrrr}}
\\toprule
Method & Latency & Memory & Quality \\\\
\\midrule
Baseline & {n * 3}.2 & {n * 11}.4 & {80 + n} \\\\
Optimised & {n * 2}.1 & {n * 9}.7 & {88 + n} \\\\
\\bottomrule
\\end{{tabular}}
\\end{{table}}
"""
        for n in range(1, CORPUS_SECTIONS + 1)
    )
    return f"""\\documentclass{{article}}
\\usepackage{{amsmath,amssymb,booktabs}}
\\title{{Benchmark Report {index}}}
\\author{{FerriTeX Benchmark Suite}}
\\begin{{document}}
\\maketitle
\\begin{{abstract}}
A generated multi-page report used to measure compilation latency and memory
behaviour across representative business and academic documents.
\\end{{abstract}}
{sections}
\\end{{document}}
"""


@dataclass
class Stats:
    p50_ms: float
    p95_ms: float
    mean_ms: float
    pages: int


@dataclass
class Report:
    engine: str
    docs: int
    single: Stats
    batch_seconds: float
    docs_per_second: float
    peak_rss_mb: float
    warnings: list[str] = field(default_factory=list)


def percentile(values: list[float], fraction: float) -> float:
    ordered = sorted(values)
    if not ordered:
        return 0.0
    index = min(len(ordered) - 1, round(fraction * (len(ordered) - 1)))
    return ordered[index]


def measure_fast(documents: list[str], repeat: int) -> Report:
    timings: list[float] = []
    pages = 1
    warnings: list[str] = []
    # Warm up the font cache and allocator, exactly as a server would.
    for document in documents[:2]:
        ferritex.compile(document)
    for _ in range(repeat):
        for document in documents:
            started = time.perf_counter()
            result = ferritex.compile_detailed(document)
            timings.append((time.perf_counter() - started) * 1000)
            pages = result.page_count
            warnings.extend(result.warnings)

    started = time.perf_counter()
    ferritex.compile_batch(documents)
    batch_seconds = time.perf_counter() - started

    return Report(
        engine="ferritex (fast)",
        docs=len(documents),
        single=Stats(
            p50_ms=percentile(timings, 0.50),
            p95_ms=percentile(timings, 0.95),
            mean_ms=statistics.fmean(timings),
            pages=pages,
        ),
        batch_seconds=batch_seconds,
        docs_per_second=len(documents) / batch_seconds if batch_seconds else 0.0,
        peak_rss_mb=peak_rss_mb(),
        warnings=sorted(set(warnings)),
    )


def measure_typical(repeat: int) -> Stats:
    """Warm latency for the short technical report."""
    document = typical_document()
    for _ in range(5):
        ferritex.compile(document)
    timings: list[float] = []
    pages = 1
    for _ in range(repeat):
        started = time.perf_counter()
        result = ferritex.compile_detailed(document)
        timings.append((time.perf_counter() - started) * 1000)
        pages = result.page_count
    return Stats(
        p50_ms=percentile(timings, 0.50),
        p95_ms=percentile(timings, 0.95),
        mean_ms=statistics.fmean(timings),
        pages=pages,
    )


def peak_rss_mb() -> float:
    try:
        import resource
    except ImportError:  # pragma: no cover - Windows
        return 0.0
    usage = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return usage / (1024 * 1024) if sys.platform == "darwin" else usage / 1024


def measure_pdflatex(documents: list[str], repeat: int) -> Report | None:
    binary = shutil.which("pdflatex")
    if binary is None:
        return None
    timings: list[float] = []
    with tempfile.TemporaryDirectory() as workdir:
        for _ in range(repeat):
            for index, document in enumerate(documents):
                target = Path(workdir) / f"doc{index}.tex"
                target.write_text(document, encoding="utf-8")
                started = time.perf_counter()
                subprocess.run(
                    [binary, "-interaction=nonstopmode", "-halt-on-error", target.name],
                    cwd=workdir,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    check=True,
                )
                timings.append((time.perf_counter() - started) * 1000)

        started = time.perf_counter()
        for index, document in enumerate(documents):
            target = Path(workdir) / f"batch{index}.tex"
            target.write_text(document, encoding="utf-8")
            subprocess.run(
                [binary, "-interaction=nonstopmode", "-halt-on-error", target.name],
                cwd=workdir,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=True,
            )
        batch_seconds = time.perf_counter() - started

    return Report(
        engine="pdflatex",
        docs=len(documents),
        single=Stats(
            p50_ms=percentile(timings, 0.50),
            p95_ms=percentile(timings, 0.95),
            mean_ms=statistics.fmean(timings),
            pages=0,
        ),
        batch_seconds=batch_seconds,
        docs_per_second=len(documents) / batch_seconds if batch_seconds else 0.0,
        peak_rss_mb=0.0,
    )


def markdown_table(reports: list[Report]) -> str:
    lines = [
        "| Engine | p50 (ms) | p95 (ms) | Batch (s) | Docs/s | Peak RSS (MB) |",
        "| --- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for report in reports:
        rss = f"{report.peak_rss_mb:.1f}" if report.peak_rss_mb else "n/a"
        lines.append(
            f"| {report.engine} | {report.single.p50_ms:.1f} | "
            f"{report.single.p95_ms:.1f} | {report.batch_seconds:.2f} | "
            f"{report.docs_per_second:.0f} | {rss} |"
        )
    return "\n".join(lines)


def speedup_svg(reports: list[Report]) -> str:
    fast = next((r for r in reports if r.engine.startswith("ferritex")), None)
    slow = next((r for r in reports if r.engine == "pdflatex"), None)
    if fast is None or slow is None or fast.single.p50_ms <= 0:
        return ""
    factor = slow.single.p50_ms / fast.single.p50_ms
    fast_width = 120
    slow_width = max(140, min(760, fast_width * factor))
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="800" height="140" viewBox="0 0 800 140">
  <style>
    text {{ font-family: ui-sans-serif, system-ui, sans-serif; font-size: 14px; fill: #111; }}
    .label {{ font-weight: 600; }}
    .value {{ font-variant-numeric: tabular-nums; }}
  </style>
  <text x="0" y="20" class="label">Single-document latency (p50, lower is better)</text>
  <rect x="0" y="42" width="{fast_width}" height="28" rx="4" fill="#2f6feb"/>
  <text x="{fast_width + 10}" y="62" class="value">FerriTeX {fast.single.p50_ms:.1f} ms</text>
  <rect x="0" y="86" width="{slow_width:.0f}" height="28" rx="4" fill="#b6bcc8"/>
  <text x="{slow_width + 10:.0f}" y="106" class="value">pdflatex {slow.single.p50_ms:.1f} ms</text>
  <text x="{slow_width + 10:.0f}" y="126" class="value">{factor:.0f}× faster</text>
</svg>
"""


def main() -> int:
    parser = argparse.ArgumentParser(description="FerriTeX benchmark suite")
    parser.add_argument("--docs", type=int, default=100, help="corpus size (default 100)")
    parser.add_argument("--repeat", type=int, default=1, help="timing repetitions per document")
    parser.add_argument("--json", type=Path, help="write machine-readable results here")
    parser.add_argument("--no-pdflatex", action="store_true", help="skip the pdflatex comparison")
    parser.add_argument(
        "--svg", type=Path, default=Path("benchmarks/results.svg"), help="speedup chart path"
    )
    args = parser.parse_args()
    if args.docs < 1 or args.repeat < 1:
        parser.error("--docs and --repeat must be positive")

    documents = [academic_document(i) for i in range(args.docs)]

    reports = [measure_fast(documents, args.repeat)]
    typical = measure_typical(max(50, args.repeat * 50))
    if not args.no_pdflatex:
        baseline = measure_pdflatex(documents, args.repeat)
        if baseline is not None:
            reports.append(baseline)
        else:
            print("pdflatex not found; skipping the comparison", file=sys.stderr)

    table = markdown_table(reports)
    print()
    print(
        f"Short technical report: p50 {typical.p50_ms:.1f} ms, "
        f"p95 {typical.p95_ms:.1f} ms, {typical.pages} page(s)"
    )
    print()
    print(table)
    print()

    svg = speedup_svg(reports)
    if svg:
        args.svg.parent.mkdir(parents=True, exist_ok=True)
        args.svg.write_text(svg, encoding="utf-8")
        print(f"speedup chart written to {args.svg}")

    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(
            json.dumps(
                {
                    "repeat": args.repeat,
                    "short_report": asdict(typical),
                    "reports": [asdict(r) for r in reports],
                },
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )
        print(f"results written to {args.json}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
