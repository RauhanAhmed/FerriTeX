"""FerriTeX — in-memory, Rust-backed LaTeX to PDF."""

from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Literal, TypeAlias

from ._ferritex import AssetNotFoundError as AssetNotFoundError
from ._ferritex import BatchResult as BatchResult
from ._ferritex import CompilationError as CompilationError
from ._ferritex import CompileOptions as CompileOptions
from ._ferritex import CompileResult as CompileResult
from ._ferritex import FerriTeXError as FerriTeXError
from ._ferritex import LaTeXSyntaxError as LaTeXSyntaxError
from ._ferritex import UnsupportedFeatureError as UnsupportedFeatureError
from ._ferritex import __version__ as __version__

Engine: TypeAlias = Literal["fast", "full", "auto"]

class FullEngineNotInstalledError(FerriTeXError, ImportError):
    """``engine="full"`` was requested but the companion wheel is absent."""

MISSING_ENGINE_HINT: str

@dataclass(slots=True)
class DetailedResult:
    pdf: bytes
    engine_used: str
    compile_time_ms: float
    warnings: list[str]
    page_count: int
    typst_source: str | None

def compile(
    latex: str,
    engine: Engine = ...,
    assets: Mapping[str, bytes] | None = ...,
    margin: str | None = ...,
    font_size: str | None = ...,
    *,
    options: CompileOptions | None = ...,
) -> bytes: ...
def compile_detailed(
    latex: str,
    engine: Engine = ...,
    assets: Mapping[str, bytes] | None = ...,
    margin: str | None = ...,
    font_size: str | None = ...,
    *,
    options: CompileOptions | None = ...,
    debug: bool = ...,
) -> DetailedResult: ...
def compile_file(
    input_path: str | Path,
    output_path: str | Path | None = ...,
    engine: Engine = ...,
    *,
    assets: Mapping[str, bytes] | None = ...,
    include_sibling_assets: bool = ...,
    margin: str | None = ...,
    font_size: str | None = ...,
    options: CompileOptions | None = ...,
) -> Path: ...
def compile_batch(
    documents: Iterable[str],
    engine: Engine = ...,
    assets: Mapping[str, bytes] | None = ...,
    max_workers: int | None = ...,
    *,
    margin: str | None = ...,
    font_size: str | None = ...,
    options: CompileOptions | None = ...,
) -> list[bytes]: ...
def compile_files(
    paths: Iterable[str | Path],
    engine: Engine = ...,
    *,
    assets: Mapping[str, bytes] | None = ...,
    margin: str | None = ...,
    font_size: str | None = ...,
    options: CompileOptions | None = ...,
) -> list[bytes]: ...
def validate(
    latex: str,
    assets: Mapping[str, bytes] | None = ...,
) -> dict[str, object]: ...
