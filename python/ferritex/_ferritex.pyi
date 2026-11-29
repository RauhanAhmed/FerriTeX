"""Type stubs for FerriTeX's native extension module."""

from collections.abc import Sequence

class FerriTeXError(Exception):
    """Base class for every FerriTeX failure."""

class LaTeXSyntaxError(FerriTeXError):
    """The LaTeX source is malformed."""

class UnsupportedFeatureError(FerriTeXError):
    """The document uses a feature the fast engine cannot transpile."""

class AssetNotFoundError(FerriTeXError):
    """An image, class file, or include target was missing."""

class FullEngineNotInstalledError(FerriTeXError):
    """The full TeX engine was requested but is not installed."""

class CompilationError(FerriTeXError):
    """Layout or PDF export failed after successful parsing."""

class CompileOptions:
    """Per-compilation overrides that win over the document preamble."""

    margin: str | None
    font_size: str | None

    def __init__(
        self,
        margin: str | None = None,
        font_size: str | None = None,
    ) -> None: ...

class CompileResult:
    """The result of a successful compilation."""

    @property
    def pdf(self) -> bytes: ...
    @property
    def warnings(self) -> list[str]: ...
    @property
    def typst_source(self) -> str: ...
    @property
    def page_count(self) -> int: ...
    @property
    def compile_time_ms(self) -> float: ...
    def __len__(self) -> int: ...
    def save(self, path: str) -> int: ...

class BatchResult:
    """A batch of compiled documents, in input order."""

    @property
    def results(self) -> list[CompileResult]: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int) -> CompileResult: ...

def compile(
    latex: str,
    assets: dict[str, bytes] | None = None,
    options: CompileOptions | None = None,
) -> CompileResult: ...
def compile_batch(
    documents: Sequence[str],
    assets: dict[str, bytes] | None = None,
    options: CompileOptions | None = None,
) -> BatchResult: ...

__version__: str
