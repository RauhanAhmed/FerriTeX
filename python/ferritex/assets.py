"""Safe discovery of local files referenced by a LaTeX document."""

from __future__ import annotations

import os
import re
from collections.abc import Iterator, Mapping
from pathlib import Path

MAX_ASSET_BYTES = 50 * 1024 * 1024
# Keep the exact aliases in sync with ferritex-core's resolve_shim.
_BUILTIN_CLASSES = {
    "article",
    "report",
    "book",
    "scrartcl",
    "scrreprt",
    "scrbook",
    "amsart",
    "amsbook",
    "revtex4",
    "revtex4-1",
    "revtex4-2",
    "elsarticle",
    "llncs",
    "acmart",
    "memoir",
    "extarticle",
    "extreport",
    "extbook",
    "jakes_resume",
    "ieeetran",
}
_REF_RE = re.compile(
    r"\\(?P<command>includegraphics|input|include|documentclass)\*?"
    r"(?:\s*\[[^]]*\])?\s*\{\s*(?P<name>[^{}]+?)\s*\}"
)
_COMMENT_RE = re.compile(r"(?<!\\)((?:\\\\)*)%[^\n]*")


def _safe_relative(root: Path, relative: str) -> Path:
    """Resolve a referenced path and reject traversal, symlinks, and escapes."""
    if not relative or any(char in relative for char in "\x00\\:") or Path(relative).is_absolute():
        raise ValueError(f"invalid asset path: {relative!r}")
    candidate = root / relative
    # Check every existing component before resolve() follows a symlink.
    current = root
    for component in Path(relative).parts:
        if component in ("", "."):
            continue
        if component == "..":
            raise ValueError(f"asset path escapes source directory: {relative!r}")
        current /= component
        if current.is_symlink():
            raise ValueError(f"symlink assets are not allowed: {relative!r}")
    resolved = candidate.resolve(strict=False)
    if resolved != root and root not in resolved.parents:
        raise ValueError(f"asset path escapes source directory: {relative!r}")
    return resolved


def _candidates(name: str, kind: str) -> list[str]:
    if kind == "image" and not Path(name).suffix:
        return [f"{name}.{ext}" for ext in ("png", "jpg", "jpeg", "svg", "pdf", "gif", "webp")] + [
            name
        ]
    if kind == "input" and not Path(name).suffix:
        return [f"{name}.tex", name]
    return [name]


def _references(latex: str) -> Iterator[tuple[str, str]]:
    for match in _REF_RE.finditer(_COMMENT_RE.sub(r"\1", latex)):
        name = match.group("name").strip().strip('"')
        command = match.group("command")
        if command == "documentclass":
            if name.lower() not in _BUILTIN_CLASSES:
                yield f"{name}.cls", "class"
        elif command == "includegraphics":
            yield name, "image"
        else:
            yield name, "input"


def _image_by_basename(root: Path, candidates: list[str]) -> Path | None:
    # Match the fast engine's unique-basename lookup. Inspect directory entries,
    # not contents; skip hidden directories and never descend into symlinks.
    matches: list[Path] = []
    for directory, dirs, files in os.walk(root, followlinks=False):
        dirs[:] = [name for name in dirs if not name.startswith(".")]
        for name in files:
            if name in candidates:
                relative = (Path(directory) / name).relative_to(root).as_posix()
                path = _safe_relative(root, relative)
                if path.is_file():
                    matches.append(path)
                if len(matches) > 1:
                    raise ValueError(f"ambiguous image reference: {candidates[0]!r}")
    return matches[0] if matches else None


def referenced_assets(
    source: Path,
    latex: str,
    *,
    supplied: Mapping[str, bytes] | None = None,
    max_bytes: int = MAX_ASSET_BYTES,
) -> dict[str, bytes]:
    """Load only existing local assets explicitly referenced by ``latex``.

    Missing references remain absent so the compiler can return its structured
    ``AssetNotFoundError``. Existing symlinks and paths outside the project are
    rejected before any bytes are read.
    """
    root = source.parent.resolve()
    assets = dict(supplied or {})
    remaining = max_bytes - sum(map(len, assets.values()))
    if remaining < 0:
        raise ValueError(f"assets exceed the {max_bytes}-byte limit")
    scanned: set[str] = set()

    def scan(text: str, depth: int) -> None:
        if depth > 16:
            raise ValueError("asset discovery exceeded the include nesting limit")
        nonlocal remaining
        for name, kind in _references(text):
            candidates = _candidates(name, kind)
            paths = [_safe_relative(root, candidate) for candidate in candidates]
            keys = [path.relative_to(root).as_posix() for path in paths]
            key = next((key for key in keys if key in assets), None)
            if key is None:
                path = next((path for path in paths if path.is_file()), None)
                if path is None and kind == "image" and "/" not in name:
                    path = _image_by_basename(root, candidates)
                if path is None:
                    continue
                key = path.relative_to(root).as_posix()
                if key not in assets:
                    with path.open("rb") as file:
                        data = file.read(remaining + 1)
                    if len(data) > remaining:
                        raise ValueError(f"assets exceed the {max_bytes}-byte limit")
                    remaining -= len(data)
                    assets[key] = data
            if kind == "input" and key not in scanned:
                scanned.add(key)
                try:
                    included = assets[key].decode("utf-8")
                except UnicodeDecodeError:
                    continue  # The compiler reports a structured asset error.
                scan(included, depth + 1)

    scan(latex, 0)
    return assets
