"""Guard package metadata and prevent unintentional tag/version mismatches."""

import os
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MANIFESTS = (
    ROOT / "pyproject.toml",
    ROOT / "crates/ferritex-tectonic/pyproject.toml",
    ROOT / "packages/ferritex-mcp/pyproject.toml",
)


def load(path: Path) -> dict:
    with path.open("rb") as file:
        return tomllib.load(file)


def main() -> None:
    workspace = load(ROOT / "Cargo.toml")["workspace"]["package"]
    for path in MANIFESTS:
        project = load(path)["project"]
        for field in ("version", "license"):
            if project[field] != workspace[field]:
                raise SystemExit(f"{path.relative_to(ROOT)}: {field} disagrees with Cargo.toml")
        if (
            path.parent != ROOT
            and (path.parent / "LICENSE").read_bytes() != (ROOT / "LICENSE").read_bytes()
        ):
            raise SystemExit(f"{path.relative_to(ROOT)}: shipped LICENSE differs from root LICENSE")

    ref = os.environ.get("GITHUB_REF", "")
    tag = f"refs/tags/v{workspace['version']}"
    if ref.startswith("refs/tags/") and ref != tag:
        raise SystemExit(f"Expected {tag}, got {ref}")


if __name__ == "__main__":
    main()
