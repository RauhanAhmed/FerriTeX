"""Property-based fuzzing.

Every generated input must either produce a valid PDF or raise a structured
``FerriTeXError`` — never a panic, a segfault, or a hang.
"""

from __future__ import annotations

import time

import ferritex
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

COMMANDS = [
    r"\textbf",
    r"\textit",
    r"\emph",
    r"\underline",
    r"\section",
    r"\subsection",
    r"\frac",
    r"\sqrt",
    r"\sum",
    r"\int",
    r"\item",
    r"\begin{itemize}",
    r"\end{itemize}",
    r"\begin{enumerate}",
    r"\end{enumerate}",
    r"\begin{equation}",
    r"\end{equation}",
    r"\begin{tabular}{lr}",
    r"\end{tabular}",
    r"\toprule",
    r"\midrule",
    r"\bottomrule",
    r"\cite",
    r"\ref",
    r"\label",
    r"\includegraphics",
    r"\color",
    r"\textcolor",
    r"\newcommand{\foo}{bar}",
    r"\def\baz{qux}",
    r"\hfill",
    r"\\",
    r"&",
    r"$",
    r"$$",
    r"{",
    r"}",
    r"%",
    r"\0",
    r"\a",
]

UNICODE = st.sampled_from(
    [
        "a",
        "Z",
        "0",
        " ",
        "\n",
        "\t",
        "é",
        "ü",
        "ñ",
        "α",
        "β",
        "∑",
        "∞",
        "—",
        "…",
        "🎉",
        "中文",
        "\x00",
    ]
)


def wrap(body: str, documentclass: str = "article") -> str:
    return f"\\documentclass{{{documentclass}}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"


@st.composite
def latex_soup(draw: st.DrawFn) -> str:
    pieces = draw(
        st.lists(
            st.one_of(
                st.sampled_from(COMMANDS),
                UNICODE,
                st.text(
                    alphabet=st.characters(
                        blacklist_categories=("Cs",),  # exclude lone surrogates
                    ),
                    max_size=12,
                ),
            ),
            max_size=30,
        )
    )
    return wrap(" ".join(pieces))


@settings(
    max_examples=250,
    deadline=None,
    suppress_health_check=[HealthCheck.too_slow, HealthCheck.data_too_large],
)
@given(latex_soup())
def test_fuzz_always_terminates_with_structured_result(source: str) -> None:
    started = time.perf_counter()
    try:
        pdf = ferritex.compile(source)
    except ferritex.FerriTeXError:
        pass
    else:
        assert pdf.startswith(b"%PDF-")
        assert pdf.rstrip().endswith(b"%%EOF")
    finally:
        elapsed = time.perf_counter() - started
    assert elapsed < 2.0, f"compilation took {elapsed:.2f}s"


@settings(max_examples=120, deadline=None)
@given(st.text(max_size=400))
def test_fuzz_arbitrary_text_never_panics(text: str) -> None:
    try:
        ferritex.compile(text)
    except ferritex.FerriTeXError:
        pass


@settings(max_examples=100, deadline=None)
@given(
    st.lists(
        st.sampled_from(
            ["\\section{", "}", "{", "$", "\\frac{", "\\begin{itemize}", "\\end{itemize}"]
        ),
        min_size=1,
        max_size=8,
    )
)
def test_fuzz_unbalanced_delimiters(parts: list[str]) -> None:
    source = wrap(" ".join(parts))
    try:
        ferritex.compile(source)
    except ferritex.FerriTeXError:
        pass


def test_known_adversarial_inputs() -> None:
    adversarial = [
        "",
        " ",
        "\x00" * 100,
        "{}" * 500,
        "$" * 51,
        "{" * 500,
        "}" * 500,
        wrap(r"\def\a{\a}\a"),
        wrap(r"\input{/etc/passwd}"),
        wrap(r"\write18{rm -rf /}"),
        wrap(r"\directlua{os.exit()}"),
        wrap(r"\includegraphics{../../../../etc/passwd}"),
        wrap("🎉" * 200),
        wrap("x" * 100_000),
        "\\documentclass{article}",
        wrap(r"\verb|unclosed"),
    ]
    for source in adversarial:
        started = time.perf_counter()
        try:
            pdf = ferritex.compile(source)
        except ferritex.FerriTeXError:
            pass
        else:
            assert pdf.startswith(b"%PDF-")
        assert time.perf_counter() - started < 3.0


def test_deeply_nested_braces() -> None:
    source = wrap("{" * 200 + "x" + "}" * 200)
    try:
        ferritex.compile(source)
    except ferritex.FerriTeXError:
        pass


def test_huge_input_rejected_or_handled() -> None:
    body = "word " * 200_000
    try:
        ferritex.compile(wrap(body))
    except ferritex.FerriTeXError:
        pass
