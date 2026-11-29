use std::collections::HashMap;

fn main() {
    let latex = r"\documentclass{article}
\usepackage{tikz}
\begin{document}
\section{TikZ test}
\begin{tikzpicture}
  \draw[thick, ->] (0,0) -- (2,0);
  \draw[thick, ->] (0,0) -- (0,2);
  \draw (1,1) circle (0.5);
\end{tikzpicture}
Normal text after the diagram.
\end{document}";
    match _ferritex_tectonic::compile(latex, &HashMap::new()) {
        Ok(out) => {
            std::fs::write("/tmp/full_engine.pdf", &out.pdf).unwrap();
            println!("OK {} bytes, {:.0} ms", out.pdf.len(), out.compile_time_ms);
        }
        Err(e) => {
            eprintln!("ERROR: {e}");
            std::process::exit(1);
        }
    }
}
