//! Criterion benchmarks for the `ferritex-core` engine.
//!
//! Run with:
//!
//! ```bash
//! cargo bench -p ferritex-core
//! ```
//!
//! The HTML report lands in `target/criterion/report/index.html`.

use std::collections::HashMap;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use ferritex_core::{compile, compile_batch, CompileOptions};

fn minimal() -> String {
    r"\documentclass{article}\begin{document}Hello, world.\end{document}".to_string()
}

fn math_heavy() -> String {
    r"\documentclass{article}
\usepackage{amsmath,amssymb}
\title{Foundations of Computational Typography}
\author{Ada Lovelace}
\begin{document}
\maketitle
\section{Introduction}
The problem of optimal line breaking was posed by Knuth and Plass.
Consider a paragraph of width $w$ and boxes with widths $b_1, \dots, b_n$.
\begin{equation}
  D = \sum_{i=1}^{n} \left( \frac{w - \sum_{j \in L_i} b_j}{\sigma} \right)^{2}.
\end{equation}
\section{Results}
\begin{align}
  (a + b)^2 &= a^2 + 2ab + b^2 \\
  a^2 - b^2 &= (a + b)(a - b).
\end{align}
\end{document}"
        .to_string()
}

fn tables() -> String {
    r"\documentclass{article}
\usepackage{booktabs}
\begin{document}
\section{Tables}
\begin{table}[htbp]
\centering
\caption{Latency by engine.}
\begin{tabular}{lrrr}
\toprule
Engine & 1 page & 10 pages & 100 pages \\
\midrule
Fast & 6.2 & 11.4 & 92.1 \\
Full & 180.5 & 412.7 & 3840.2 \\
\bottomrule
\end{tabular}
\end{table}
\end{document}"
        .to_string()
}

fn bench_single(c: &mut Criterion) {
    let cases = [
        ("minimal", minimal()),
        ("math_heavy", math_heavy()),
        ("tables", tables()),
    ];
    let mut group = c.benchmark_group("compile/single");
    for (name, source) in &cases {
        // Warm the font cache so we measure steady-state latency.
        compile(source, &HashMap::new(), &CompileOptions::default()).unwrap();
        group.bench_with_input(BenchmarkId::from_parameter(name), name, |b, _| {
            b.iter(|| compile(source, &HashMap::new(), &CompileOptions::default()).unwrap());
        });
    }
    group.finish();
}

fn bench_batch(c: &mut Criterion) {
    let documents = vec![math_heavy(); 32];
    compile_batch(&documents, &HashMap::new(), &CompileOptions::default()).unwrap();

    let mut group = c.benchmark_group("compile/batch");
    group.throughput(Throughput::Elements(documents.len() as u64));
    group.bench_function("32 math-heavy documents", |b| {
        b.iter(|| compile_batch(&documents, &HashMap::new(), &CompileOptions::default()).unwrap());
    });
    group.finish();
}

criterion_group!(benches, bench_single, bench_batch);
criterion_main!(benches);
