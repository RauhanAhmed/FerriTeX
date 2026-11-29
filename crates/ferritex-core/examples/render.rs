use std::collections::HashMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("usage: render <fixture.tex> [out.pdf]");
    let out_path = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "/tmp/ferritex-out.pdf".to_string());
    let latex = std::fs::read_to_string(path).expect("read fixture");

    // Auto-load sibling assets referenced by \includegraphics, walking
    // subdirectories so figures/ works too.
    let mut assets = HashMap::new();
    let base = std::path::Path::new(path)
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    let mut stack = vec![base.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                if let Ok(relative) = p.strip_prefix(&base) {
                    if let Some(name) = relative.to_str() {
                        if let Ok(bytes) = std::fs::read(&p) {
                            assets.insert(name.to_string(), bytes);
                        }
                    }
                }
            }
        }
    }

    match ferritex_core::compile(&latex, &assets, &Default::default()) {
        Ok(out) => {
            std::fs::write(&out_path, &out.pdf).unwrap();
            println!(
                "OK {} pages, {:.2} ms, {} warnings",
                out.page_count,
                out.compile_time_ms,
                out.warnings.len()
            );
            for w in &out.warnings {
                println!("  warn: {w}");
            }
        }
        Err(e) => {
            eprintln!("ERROR: {e}");
            std::process::exit(1);
        }
    }
}
