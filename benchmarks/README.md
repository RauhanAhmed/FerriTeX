# Reproduce the README demo

The demo uses 50 generated academic reports with equations and tables. It times
FerriTeX's release-mode `compile_batch` with default Rayon scheduling and one
`pdflatex` invocation per report, both sequentially and with six workers. The
corpus doesn't need a second pass to resolve references. Each workflow gets one
warm-up and three timed runs; execution order rotates. CLI startup and PDF
writes are timed; source staging, reading CLI output, and PDF validation aren't.
Validation checks the report title, final section, and a table entry in every
PDF. It does not establish identical pagination or layout.

The [recorded samples](demo-results.json) are from a six-core Intel Core
i7-9750H Mac on macOS 26.2, using CPython 3.13.7 and TinyTeX-1 (TeX Live 2026).

With `pdflatex` on `PATH` and FerriTeX, `pypdf`, and Pillow installed:

```sh
python benchmarks/measure_demo.py > /tmp/ferritex-batch.json
python benchmarks/render_demo.py /tmp/ferritex-batch.json demo.gif --font /path/to/Arial.ttf
```
