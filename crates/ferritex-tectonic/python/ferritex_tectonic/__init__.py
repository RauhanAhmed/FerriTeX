"""FerriTeX full TeX engine (companion wheel for ``ferritex[full]``).

This package wraps `Tectonic <https://tectonic-typesetting.github.io>`_ to
provide broader LaTeX compatibility for documents the in-memory fast engine
declines: TikZ, PGFPlots, arbitrary ``.cls`` files, and legacy packages.

The module is consumed by :mod:`ferritex` when ``engine="full"`` or
``engine="auto"`` is requested. You normally do not call it directly::

    import ferritex
    pdf = ferritex.compile(source, engine="auto")   # falls back here if needed

Tectonic caches its format file and CTAN bundle in the standard OS user cache,
so only the very first compilation on a machine pays the download cost.
"""

from __future__ import annotations

from ._ferritex_tectonic import __version__, available, compile

__all__ = ["__version__", "available", "compile"]
