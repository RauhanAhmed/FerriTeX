"""The FerriTeX exception hierarchy.

Every exception derives from :class:`FerriTeXError`. ``FullEngineNotInstalledError``
also derives from :class:`ImportError` because it signals a missing optional
dependency.
"""

from __future__ import annotations

from . import (
    AssetNotFoundError,
    CompilationError,
    FerriTeXError,
    FullEngineNotInstalledError,
    LaTeXSyntaxError,
    UnsupportedFeatureError,
)

__all__ = [
    "AssetNotFoundError",
    "CompilationError",
    "FerriTeXError",
    "FullEngineNotInstalledError",
    "LaTeXSyntaxError",
    "UnsupportedFeatureError",
]
