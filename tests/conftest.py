"""Shared pytest helpers for the FerriTeX test suite."""

from __future__ import annotations

from pathlib import Path

import pytest

FIXTURES = Path(__file__).resolve().parent / "fixtures"

OK_FIXTURES = [
    "minimal.tex",
    "math_heavy.tex",
    "tables_booktabs.tex",
    "jakes_resume.tex",
    "ieee_two_column.tex",
    "with_images.tex",
    "unicode_accents.tex",
    "custom_local_cls.tex",
    "overleaf_titlesec_cv.tex",
    "overleaf_minipage_cv.tex",
    "overleaf_modern_report.tex",
    "overleaf_stem_paper.tex",
]

FAILING_FIXTURES = [
    "legacy_tikz.tex",
    "malformed_braces.tex",
    "recursive_macro.tex",
    "empty.tex",
    "overleaf_wrapfig.tex",
]


def fixture_path(name: str) -> Path:
    return FIXTURES / name


def load_assets(source: Path) -> dict[str, bytes]:
    """Load every non-.tex file under the fixture tree, keyed by relative path."""
    assets: dict[str, bytes] = {}
    for path in source.parent.rglob("*"):
        if path.is_file() and path.suffix.lower() != ".tex":
            assets[path.relative_to(source.parent).as_posix()] = path.read_bytes()
    return assets


@pytest.fixture(scope="session")
def fixtures_dir() -> Path:
    return FIXTURES
