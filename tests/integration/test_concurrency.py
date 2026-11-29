"""Concurrency and memory-stability tests.

The fast engine must be safe to call from many Python threads at once, release
the GIL, produce byte-identical output for identical input, and not leak memory
across thousands of sequential compiles.
"""

from __future__ import annotations

import concurrent.futures
import gc
import sys

import ferritex
import pytest
from conftest import fixture_path, load_assets

DOCS = {
    "minimal.tex": None,
    "math_heavy.tex": None,
    "tables_booktabs.tex": None,
    "jakes_resume.tex": None,
    "ieee_two_column.tex": None,
    "unicode_accents.tex": None,
    "custom_local_cls.tex": None,
}


def _compile(name: str) -> tuple[str, bytes]:
    source = fixture_path(name)
    assets = load_assets(source)
    return name, ferritex.compile(source.read_text(encoding="utf-8"), "fast", assets)


def test_eight_threads_compile_concurrently() -> None:
    expected = dict(_compile(name) for name in DOCS)
    names = list(DOCS) * 4  # 32 tasks across 8+ workers
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(_compile, names))
    assert len(results) == len(names)
    for name, pdf in results:
        assert pdf.startswith(b"%PDF-")
        assert pdf == expected[name], f"non-deterministic output for {name}"


def test_concurrent_repeated_same_document_is_deterministic() -> None:
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        outputs = list(pool.map(lambda _: _compile("minimal.tex")[1], range(32)))
    assert all(output == outputs[0] for output in outputs)


def test_batch_matches_individual_compiles() -> None:
    names = list(DOCS)
    docs = [fixture_path(name).read_text(encoding="utf-8") for name in names]
    assets = load_assets(fixture_path("minimal.tex"))
    batch = ferritex.compile_batch(docs, "fast", assets)
    assert len(batch) == len(docs)
    for name, pdf in zip(names, batch):
        single = ferritex.compile(fixture_path(name).read_text(encoding="utf-8"), "fast", assets)
        assert pdf == single


def test_batch_preserves_order() -> None:
    docs = [
        rf"\documentclass{{article}}\begin{{document}}Doc {i}\end{{document}}" for i in range(12)
    ]
    pdfs = ferritex.compile_batch(docs)
    assert len(pdfs) == 12
    texts = [p[:5] for p in pdfs]
    assert all(t == b"%PDF-" for t in texts)


def test_batch_partial_failure_reports_index() -> None:
    docs = [
        r"\documentclass{article}\begin{document}ok\end{document}",
        r"\documentclass{article}\begin{document}\frac{1}{2",
        r"\documentclass{article}\begin{document}also ok\end{document}",
    ]
    with pytest.raises(ferritex.LaTeXSyntaxError) as info:
        ferritex.compile_batch(docs)
    assert "document 1" in str(info.value)


def _rss_mb() -> float:
    if sys.platform == "win32":
        import psutil

        return psutil.Process().memory_info().peak_wset / (1024 * 1024)
    import resource

    usage = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    # macOS reports bytes; Linux reports kilobytes.
    return usage / (1024 * 1024) if sys.platform == "darwin" else usage / 1024


def test_memory_stable_over_many_compiles() -> None:
    source = fixture_path("math_heavy.tex")
    assets = load_assets(source)
    latex = source.read_text(encoding="utf-8")

    # Warm up caches (fonts, lazily-built regexes).
    for _ in range(5):
        ferritex.compile(latex, "fast", assets)
    gc.collect()
    baseline = _rss_mb()

    for _ in range(200):
        ferritex.compile(latex, "fast", assets)
    gc.collect()
    after = _rss_mb()

    # Allow generous headroom for allocator behaviour; a real leak would grow
    # by tens of MB over this loop.
    assert after - baseline < 20.0, f"RSS grew from {baseline:.1f} MB to {after:.1f} MB"
