# Contributing to FerriTeX

Thanks for helping make programmatic LaTeX-to-PDF rendering easier to deploy.

## Getting set up

```bash
# Rust 1.89+ is required.
rustup toolchain install stable

# Python side.
python -m venv .venv
source .venv/bin/activate
python -m pip install 'maturin>=1.9.4,<2'

# Build the extension in place.
maturin develop --release --extras dev
```

On Windows PowerShell, use `.venv\Scripts\Activate.ps1` to activate the venv.

The default build does not require Tectonic. For the companion, install
`icu4c@78`, `graphite2`, `freetype` and `pkgconf` with Homebrew on macOS, or
`libicu-dev libgraphite2-dev libfreetype-dev libfontconfig1-dev pkg-config`
on Debian/Ubuntu. Windows uses the static vcpkg setup in the release workflow.

```bash
export PKG_CONFIG_PATH="$(brew --prefix icu4c@78)/lib/pkgconfig:$PKG_CONFIG_PATH"
```

Then run `maturin develop --release` from `crates/ferritex-tectonic` with the
same venv active. First-use full-engine tests can need a network connection.
Release wheels for the companion target macOS 15+; Linux builds use the
`manylinux_2_28` baseline.

## The gates

Every pull request must pass all of these. CI runs them too.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

ruff check python tests packages benchmarks .github/scripts crates/ferritex-tectonic/python
ruff format --check python tests packages benchmarks .github/scripts crates/ferritex-tectonic/python
mypy python/ferritex
pytest tests/unit tests/integration
pytest tests/fuzz        # property-based, 250 examples
pytest tests/visual      # SSIM against committed goldens
```

## Ground rules

- **Don't weaken tests.** If a test fails, fix the engine, not the assertion.
  Every integration test must exercise the real Rust pipeline and real PDF
  bytes — never a mock.
- **No new fast-tier I/O.** The fast engine must not touch the filesystem,
  network, or subprocesses. If a feature needs any of those, it belongs behind
  `engine="full"`.
- **Never panic across FFI.** Any new code path reachable from Python must
  return a structured error rather than unwinding.
- **Keep the fallback contract.** `engine="auto"` may only fall back to the full
  engine on `UnsupportedFeatureError`. Syntax errors surface immediately.
- **Determinism matters.** Identical input must produce byte-identical PDFs.
  Avoid wall-clock timestamps and hash-ordered iteration.

## Updating visual goldens

If you intentionally change typography, regenerate the reference images and
review them before committing:

```bash
FERRITEX_UPDATE_GOLDEN=1 pytest tests/visual
git add tests/visual/golden/*.png
```

The SSIM floor is 0.98; a change that drops below it is a regression, not a
taste adjustment.

## Adding a fixture

Add realistic `.tex` files to `tests/fixtures/`, then:

1. Add the name to `OK_FIXTURES` (or `FAILING_FIXTURES`) in `tests/conftest.py`.
2. Add content assertions to `tests/integration/test_fixtures.py`.
3. Render it and check the page visually before opening the pull request.

## Commit style

Conventional Commits, imperative mood, subject under 50 characters. Explain the
*why* in the body when it is not obvious.

## Releases

Build a local fast wheel with `maturin build --release --compression-level 9`
to match release compression when measuring artifact size.

Run the Release workflow manually to build and smoke-test the platform matrix
without publishing. Before tagging, update the Cargo workspace and all three
Python versions, finalize the changelog, review bundled notices, and configure
PyPI Trusted Publishing for all three distributions. For each publisher, use
owner `RauhanAhmed`, repository `FerriTeX`, and workflow `release.yml`.
The environment must be `pypi` for `ferritex`, `pypi-tectonic` for
`ferritex-tectonic`, and `pypi-mcp` for `ferritex-mcp`.
Only a matching `v*` tag
can publish, after the artifact gates pass. Wildcard tag matching is not a
substitute for reviewing the tagged commit.

## License

Contributions to FerriTeX are licensed under [MIT](LICENSE). Third-party assets
retain their own terms.
