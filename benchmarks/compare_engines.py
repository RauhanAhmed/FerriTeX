"""Compare warm LaTeX engines on the same short report (requires pypdf).

The Tectonic CLI must already have the report's dependencies in its bundle
cache. To prepare it, write `typical_document()` from `bench_compile.py` to a
file and compile it once with Tectonic before running this benchmark.
"""

from __future__ import annotations

import argparse
import io
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

import ferritex
from bench_compile import percentile, typical_document
from pypdf import PdfReader


def check_pdf(pdf: bytes) -> int:
    reader = PdfReader(io.BytesIO(pdf))
    text = " ".join(page.extract_text() for page in reader.pages)
    for required in ("A Short Technical Report", "Introduction", "Results", "Latency by engine"):
        if required not in text:
            raise ValueError(f"missing expected PDF text: {required}")
    if "??" in text:
        raise ValueError("PDF contains an unresolved reference")
    return len(reader.pages)


def measure_embedded(source: str, engine: ferritex.Engine) -> tuple[float, bytes]:
    start = time.perf_counter()
    pdf = ferritex.compile(source, engine=engine)
    return (time.perf_counter() - start) * 1000, pdf


def measure_cli(source: str, command: list[str], passes: int) -> tuple[float, bytes]:
    with tempfile.TemporaryDirectory() as folder:
        Path(folder, "report.tex").write_text(source, encoding="utf-8")
        start = time.perf_counter()
        for _ in range(passes):
            result = subprocess.run(
                command,
                check=False,
                cwd=folder,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                timeout=90,
            )
            if result.returncode:
                raise RuntimeError(result.stdout.decode(errors="replace"))
        elapsed_ms = (time.perf_counter() - start) * 1000
        return elapsed_ms, Path(folder, "report.pdf").read_bytes()


def report(name: str, operation: Callable[[], tuple[float, bytes]], samples: int) -> None:
    _, warm_pdf = operation()
    pages = check_pdf(warm_pdf)
    timings = []
    for _ in range(samples):
        elapsed_ms, pdf = operation()
        if check_pdf(pdf) != pages:
            raise ValueError(f"unstable page count for {name}")
        timings.append(elapsed_ms)
    print(
        f"| {name} | {samples} | {statistics.median(timings):.2f} | "
        f"{percentile(timings, 0.95):.2f} | {pages} |",
        flush=True,
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--samples", type=int, default=20, help="samples per available engine")
    parser.add_argument("--full", action="store_true", help="also test embedded Tectonic")
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")

    source = typical_document()
    print("| Engine | Samples | Median (ms) | p95 (ms) | Pages |", flush=True)
    print("| --- | ---: | ---: | ---: | ---: |", flush=True)
    report("FerriTeX fast", lambda: measure_embedded(source, "fast"), args.samples)
    if pdflatex := shutil.which("pdflatex"):
        command = [pdflatex, "-interaction=nonstopmode", "-halt-on-error", "-no-shell-escape"]
        report(
            "pdfLaTeX CLI (two passes)",
            lambda: measure_cli(source, [*command, "report.tex"], 2),
            args.samples,
        )
    else:
        print("pdflatex not on PATH; skipping", file=sys.stderr)
    if tectonic := shutil.which("tectonic"):
        command = [tectonic, "-X", "compile", "--untrusted", "--only-cached", "report.tex"]
        report("Tectonic CLI (cached)", lambda: measure_cli(source, command, 1), args.samples)
    else:
        print("tectonic not on PATH; skipping", file=sys.stderr)
    if args.full:
        report(
            "FerriTeX full (embedded Tectonic)",
            lambda: measure_embedded(source, "full"),
            args.samples,
        )


if __name__ == "__main__":
    main()
