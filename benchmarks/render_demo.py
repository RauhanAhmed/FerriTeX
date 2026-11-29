"""Render the measured batch comparison as a compact looping GIF (Pillow)."""

import argparse
import json
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

WIDTH, HEIGHT = 960, 432
FRAMES = 22


def render(data: dict, output: Path, font_path: str) -> None:
    sizes = (13, 15, 20, 28, 34)
    fonts = {size: ImageFont.truetype(font_path, size) for size in sizes}
    values = data["median_seconds"]
    workers = data["workers"]
    count = data["documents"]
    maximum = max(values.values())
    tick = max(1, math.ceil(maximum / 4))
    end = tick * 4
    speedup = values["parallel"] / values["ferritex"]
    rows = (
        ("FerriTeX fast", "Python API · in-memory batch", values["ferritex"], "#FFA361"),
        (
            "pdfLaTeX parallel",
            f"{workers} workers · one pass per report",
            values["parallel"],
            "#68DECF",
        ),
        (
            "pdfLaTeX sequential",
            "One worker · one pass per report",
            values["sequential"],
            "#A5A9F6",
        ),
    )

    def frame(progress: float) -> Image.Image:
        image = Image.new("RGB", (WIDTH, HEIGHT), "#070B13")
        draw = ImageDraw.Draw(image)

        def label(x: int, y: int, text: str, size: int, fill: str = "#E9EFF7") -> None:
            draw.text((x, y), text, font=fonts[size], fill=fill)

        draw.rounded_rectangle((12, 12, 947, 419), radius=18, fill="#111827", outline="#33415B")
        draw.rounded_rectangle((33, 34, 136, 59), radius=9, fill="#39241E")
        label(44, 38, "FERRITEX", 15, "#FFC59E")
        label(149, 39, "MEASURED WORKFLOW COMPARISON", 13, "#A4B6CC")
        label(33, 71, f"{count} LaTeX reports to PDF", 34)
        label(35, 115, "Same source corpus  /  Median of three warmed runs", 15, "#A4B6CC")
        draw.rounded_rectangle((748, 38, 924, 129), radius=12, fill="#39241E", outline="#744530")
        label(766, 53, f"{speedup:.1f}×", 28, "#FFA361")
        label(766, 95, "parallel TeX / FerriTeX", 13, "#F7D8C2")
        draw.line((34, 149, 925, 149), fill="#2B3B50")
        plot_x, plot_width = 330, 467
        for mark in range(5):
            x = plot_x + round(mark * plot_width / 4)
            draw.line((x, 164, x, 344), fill="#26374C")
            label(x - 4, 354, f"{mark * tick}s", 13, "#A4B6CC")

        for i, (title, caption, value, color) in enumerate(rows):
            y = 169 + i * 63
            label(35, y, title, 20, color)
            label(35, y + 27, caption, 13, "#A4B6CC")
            draw.rounded_rectangle(
                (plot_x, y + 9, plot_x + plot_width, y + 29), radius=7, fill="#1D2C40"
            )
            length = round(plot_width * min(maximum * progress, value) / end)
            if length > 0:
                draw.rounded_rectangle(
                    (plot_x, y + 9, plot_x + length, y + 29), radius=min(7, length // 2), fill=color
                )
            if maximum * progress >= value:
                label(826, y + 6, f"{value:.2f} s", 20, color)

        draw.line((34, 379, 925, 379), fill="#2B3B50")
        label(35, 391, "Bars grow on a shared time scale · Animation sped up", 13, "#A4B6CC")
        label(712, 391, f"{count} PDFs checked per run", 13, "#A4B6CC")
        return image

    # Shared palette and undithered frame deltas keep static text sharp and the
    # asset small. The final frame stays on screen long enough to read.
    palette = frame(1).quantize(colors=96, dither=Image.Dither.NONE)
    frames = [
        frame(i / FRAMES).quantize(palette=palette, dither=Image.Dither.NONE)
        for i in range(FRAMES + 1)
    ]
    frames[0].save(
        output,
        save_all=True,
        append_images=frames[1:],
        duration=[90] * FRAMES + [3200],
        loop=0,
        optimize=True,
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("measurement", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--font", required=True, help="Path to a sans-serif TrueType font")
    args = parser.parse_args()
    render(json.loads(args.measurement.read_text(encoding="utf-8")), args.output, args.font)


if __name__ == "__main__":
    main()
