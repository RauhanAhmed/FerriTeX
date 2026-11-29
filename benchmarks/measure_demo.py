"""Measure the 50-report README demo. Requires pdflatex on PATH and pypdf."""

import io
import json
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import ferritex
from bench_compile import academic_document
from pypdf import PdfReader

COUNT = 50
RUNS = 3
WORKERS = 6


def validate(index: int, data: bytes) -> None:
    reader = PdfReader(io.BytesIO(data))
    text = " ".join(page.extract_text() for page in reader.pages)
    for expected in (f"Benchmark Report {index}", "Analysis 4", "Optimised"):
        if expected not in text:
            raise ValueError(f"Report {index}: missing {expected!r}")


def main() -> None:
    binary = shutil.which("pdflatex")
    if binary is None:
        raise SystemExit("pdflatex must be on PATH")
    version = subprocess.check_output([binary, "--version"], text=True).splitlines()[0]
    sources = [academic_document(i) for i in range(COUNT)]
    times: dict[str, list[float]] = {name: [] for name in ("ferritex", "sequential", "parallel")}

    def render_tex(path: Path) -> None:
        result = subprocess.run(
            [binary, "-interaction=nonstopmode", "-halt-on-error", "-no-shell-escape", path.name],
            check=False,
            cwd=path.parent,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=60,
        )
        if result.returncode:
            raise RuntimeError(result.stdout.decode(errors="replace"))

    def run(name: str) -> float:
        with tempfile.TemporaryDirectory() as folder:
            paths = [Path(folder, f"report-{i}.tex") for i in range(COUNT)]
            if name != "ferritex":
                for path, source in zip(paths, sources):
                    path.write_text(source, encoding="utf-8")
            start = time.perf_counter()
            if name == "ferritex":
                pdfs = ferritex.compile_batch(sources, engine="fast")
            elif name == "parallel":
                with ThreadPoolExecutor(max_workers=WORKERS) as pool:
                    list(pool.map(render_tex, paths))
            else:
                for path in paths:
                    render_tex(path)
            elapsed = time.perf_counter() - start
            if name != "ferritex":
                pdfs = [path.with_suffix(".pdf").read_bytes() for path in paths]
            if len(pdfs) != COUNT:
                raise ValueError(f"{name}: expected {COUNT} PDFs")
            for index, data in enumerate(pdfs):
                validate(index, data)
            return elapsed

    for name in times:
        run(name)
    names = list(times)
    for offset in range(RUNS):
        for name in names[offset:] + names[:offset]:
            times[name].append(run(name))

    print(
        json.dumps(
            {
                "documents": COUNT,
                "workers": WORKERS,
                "platform": platform.platform(),
                "python": platform.python_version(),
                "ferritex": ferritex.__version__,
                "pdflatex": version,
                "samples_seconds": times,
                "median_seconds": {
                    name: statistics.median(values) for name, values in times.items()
                },
            },
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
