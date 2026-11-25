//! The looks of this build (ADR 0212): the stems of `data/models/ape *.toml`, sorted, as a slice the server falls
//! back to where no `data/` folder stands beside it (the home server's image holds the binary alone).
use std::path::Path;

fn main() {
    let dir = Path::new("../../data/models");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".toml").filter(|n| n.starts_with("ape ")).map(String::from))
        .collect();
    v.sort();
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("looks.rs");
    std::fs::write(out, format!("&{v:?}")).unwrap();
}
