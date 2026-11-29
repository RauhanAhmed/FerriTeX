"""FerriTeX command-line interface.

ferritex compile paper.tex -o paper.pdf
ferritex compile paper.tex --engine auto --margin 1in --font-size 11pt
ferritex compile paper.tex --benchmark
ferritex batch chapters/*.tex --outdir build/
ferritex validate paper.tex
"""

from __future__ import annotations

import argparse
import sys
import time
from pathlib import Path

from . import (
    MISSING_ENGINE_HINT,
    AssetNotFoundError,
    FerriTeXError,
    FullEngineNotInstalledError,
    UnsupportedFeatureError,
    __version__,
    compile_detailed,
    compile_files,
    validate,
)
from .assets import referenced_assets


def _load_assets(tex: Path, latex: str, extra: list[str], no_siblings: bool) -> dict[str, bytes]:
    assets: dict[str, bytes] = {}
    for spec in extra:
        if "=" in spec:
            key, path_str = spec.split("=", 1)
        else:
            path_str = spec
            key = Path(spec).name
        assets[key] = Path(path_str).read_bytes()
    return assets if no_siblings else referenced_assets(tex, latex, supplied=assets)


def _print_failure(exc: FerriTeXError) -> int:
    if isinstance(exc, UnsupportedFeatureError):
        print(f"unsupported: {exc}", file=sys.stderr)
        print(f"\n{MISSING_ENGINE_HINT}", file=sys.stderr)
        return 4
    if isinstance(exc, AssetNotFoundError):
        print(f"missing asset: {exc}", file=sys.stderr)
        return 5
    if isinstance(exc, FullEngineNotInstalledError):
        print(f"full engine unavailable: {exc}", file=sys.stderr)
        return 6
    print(f"error: {exc}", file=sys.stderr)
    return 1


def _cmd_compile(args: argparse.Namespace) -> int:
    tex = Path(args.input)
    if not tex.exists():
        print(f"error: {tex} does not exist", file=sys.stderr)
        return 2
    try:
        latex = tex.read_text(encoding="utf-8")
        assets = _load_assets(tex, latex, args.asset, args.no_sibling_assets)
        result = compile_detailed(
            latex,
            args.engine,
            assets,
            args.margin,
            args.font_size,
            debug=args.benchmark,
        )
    except FerriTeXError as exc:
        return _print_failure(exc)
    except (OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    out = Path(args.output) if args.output else tex.with_suffix(".pdf")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(result.pdf)

    print(
        f"{out}  ({len(result.pdf):,} bytes, {result.page_count} page(s), "
        f"{result.compile_time_ms:.1f} ms, engine={result.engine_used})"
    )
    for warning in result.warnings:
        print(f"  warning: {warning}", file=sys.stderr)
    if args.benchmark and result.typst_source:
        print("\n--- generated Typst ---", file=sys.stderr)
        print(result.typst_source, file=sys.stderr)
    return 0


def _cmd_batch(args: argparse.Namespace) -> int:
    paths = [Path(p) for p in args.inputs]
    missing = [p for p in paths if not p.exists()]
    if missing:
        for path in missing:
            print(f"error: {path} does not exist", file=sys.stderr)
        return 2

    outdir = Path(args.outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    started = time.perf_counter()
    try:
        pdfs = compile_files(
            paths,
            args.engine,
            margin=args.margin,
            font_size=args.font_size,
        )
    except FerriTeXError as exc:
        return _print_failure(exc)

    for path, pdf in zip(paths, pdfs):
        out = outdir / path.with_suffix(".pdf").name
        out.write_bytes(pdf)
        print(f"{out}  ({len(pdf):,} bytes)")
    elapsed_ms = (time.perf_counter() - started) * 1000
    print(f"\n{len(pdfs)} documents in {elapsed_ms:.0f} ms")
    return 0


def _cmd_validate(args: argparse.Namespace) -> int:
    tex = Path(args.input)
    if not tex.exists():
        print(f"error: {tex} does not exist", file=sys.stderr)
        return 2
    result = validate(tex.read_text(encoding="utf-8"))
    if result["valid"]:
        print(f"valid: {result['page_count']} page(s), {result['compile_time_ms']:.1f} ms")
        return 0
    print(f"invalid ({result['error']}): {result['message']}", file=sys.stderr)
    if result.get("line"):
        print(f"  at line {result['line']}, column {result.get('column')}", file=sys.stderr)
    if result.get("snippet"):
        print(f"  {result['snippet']}", file=sys.stderr)
    if result.get("hint"):
        print(f"  hint: {result['hint']}", file=sys.stderr)
    return 1


def _cmd_version(_: argparse.Namespace) -> int:
    print(f"ferritex {__version__}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="ferritex",
        description="Compile LaTeX to PDF without TeX Live.",
    )
    parser.add_argument("--version", action="store_true", help="print the version and exit")
    sub = parser.add_subparsers(dest="command")

    single = sub.add_parser("compile", help="compile one .tex file")
    single.add_argument("input", help="path to the .tex file")
    single.add_argument("-o", "--output", help="output PDF path (default: alongside input)")
    single.add_argument(
        "--engine",
        choices=("fast", "full", "auto"),
        default="auto",
        help="compilation engine (default: auto)",
    )
    single.add_argument("--margin", help="uniform margin, e.g. 1in or 2.5cm")
    single.add_argument("--font-size", help="base font size, e.g. 11pt")
    single.add_argument(
        "-a",
        "--asset",
        action="append",
        default=[],
        metavar="NAME=PATH",
        help="extra in-memory asset; repeatable",
    )
    single.add_argument(
        "--no-sibling-assets",
        action="store_true",
        help="do not auto-load files next to the source",
    )
    single.add_argument(
        "--benchmark",
        action="store_true",
        help="print timing details and the generated Typst source",
    )
    single.set_defaults(func=_cmd_compile)

    batch = sub.add_parser("batch", help="compile several .tex files")
    batch.add_argument("inputs", nargs="+", help="paths to .tex files")
    batch.add_argument("--outdir", default="build", help="output directory (default: build)")
    batch.add_argument(
        "--engine", choices=("fast", "full", "auto"), default="fast", help="compilation engine"
    )
    batch.add_argument("--margin", help="uniform margin override")
    batch.add_argument("--font-size", help="base font size override")
    batch.add_argument("-j", "--jobs", type=int, default=0, help="worker threads (0 = auto)")
    batch.set_defaults(func=_cmd_batch)

    validate_parser = sub.add_parser("validate", help="check a .tex file without writing a PDF")
    validate_parser.add_argument("input", help="path to the .tex file")
    validate_parser.set_defaults(func=_cmd_validate)

    version = sub.add_parser("version", help="print the version")
    version.set_defaults(func=_cmd_version)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if getattr(args, "version", False):
        return _cmd_version(args)
    if not hasattr(args, "func"):
        parser.print_help()
        return 0
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
