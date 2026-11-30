"""Visual regression suite.

Each fixture is rendered to a PNG and compared against a committed golden
reference with the Structural Similarity Index (SSIM). A drop below 0.98 means
typography or layout regressed.

Regenerate the goldens intentionally with::

    FERRITEX_UPDATE_GOLDEN=1 pytest tests/visual
"""

from __future__ import annotations

import io
import os
from pathlib import Path

import ferritex
import numpy as np
import pytest
from conftest import fixture_path, load_assets

pypdfium2 = pytest.importorskip("pypdfium2")
skimage = pytest.importorskip("skimage")
from skimage.metrics import structural_similarity

GOLDEN_DIR = Path(__file__).resolve().parent / "golden"
DPI = 150
SSIM_FLOOR = 0.98

VISUAL_FIXTURES = [
    "math_heavy.tex",
    "tables_booktabs.tex",
    "jakes_resume.tex",
    "ieee_two_column.tex",
    "overleaf_titlesec_cv.tex",
    "overleaf_minipage_cv.tex",
    "overleaf_modern_report.tex",
    "overleaf_stem_paper.tex",
]


def render_first_page(pdf: bytes) -> np.ndarray:
    document = pypdfium2.PdfDocument(io.BytesIO(pdf))
    page = document[0]
    bitmap = page.render(scale=DPI / 72)
    array = bitmap.to_numpy()[:, :, :3]
    return np.asarray(array, dtype=np.float64)


def compile_to_page(name: str) -> np.ndarray:
    source = fixture_path(name)
    pdf = ferritex.compile(source.read_text(encoding="utf-8"), "fast", load_assets(source))
    return render_first_page(pdf)


@pytest.mark.parametrize("name", VISUAL_FIXTURES)
def test_visual_matches_golden(name: str) -> None:
    GOLDEN_DIR.mkdir(parents=True, exist_ok=True)
    golden_path = GOLDEN_DIR / f"{Path(name).stem}.png"
    rendered = compile_to_page(name)

    if os.environ.get("FERRITEX_UPDATE_GOLDEN"):
        _save_png(golden_path, rendered)
        pytest.skip(f"updated golden {golden_path.name}")

    assert golden_path.exists(), f"missing golden reference: {golden_path}"
    golden = _load_png(golden_path)
    assert rendered.shape == golden.shape, f"{name} page dimensions changed"
    score = structural_similarity(rendered, golden, channel_axis=2, data_range=255.0)
    assert score >= SSIM_FLOOR, (
        f"{name} drifted from its golden reference: SSIM {score:.4f} < {SSIM_FLOOR}. "
        f"Re-run with FERRITEX_UPDATE_GOLDEN=1 if the change is intentional."
    )


@pytest.mark.parametrize("name", VISUAL_FIXTURES)
def test_render_is_non_blank(name: str) -> None:
    page = compile_to_page(name)
    # A blank page would be almost entirely white.
    ink_ratio = float((page < 200).mean())
    assert ink_ratio > 0.005, f"{name} rendered an essentially blank page"


def _save_png(path: Path, array: np.ndarray) -> None:
    try:
        from PIL import Image
    except ImportError:  # pragma: no cover - Pillow is a test dependency
        pytest.skip("Pillow is required to persist goldens")
    Image.fromarray(array.astype(np.uint8)).save(path)


def _load_png(path: Path) -> np.ndarray:
    from PIL import Image

    with Image.open(path) as image:
        return np.asarray(image.convert("RGB"), dtype=np.float64)
