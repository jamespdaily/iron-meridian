//! Compiles every `shaders/*.wgsl` to SPIR-V with naga, so building needs no
//! external shader compiler. Each output holds all of its file's entry points.
//!
//! WGSL has no includes, so a line `//!use name` is replaced by the text of
//! `shaders/lib/name.wgsl`. Library files can use others; each lands once.

use std::{env, fs, path::Path};

fn main() {
    let out_dir = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    println!("cargo:rerun-if-changed=shaders");
    let mut entries: Vec<_> = fs::read_dir("shaders").expect("shaders directory").map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries.into_iter().filter(|p| p.extension().is_some_and(|e| e == "wgsl")) {
        println!("cargo:rerun-if-changed={}", path.display());
        let source = expand(&fs::read_to_string(&path).unwrap(), &mut Vec::new());
        let module = naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| {
            panic!("{}:\n{}", path.display(), e.emit_to_string(&source));
        });
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}:\n{}", path.display(), e.emit_to_string(&source)));
        let options = naga::back::spv::Options {
            lang_version: (1, 3),
            // Flip Y so shaders use the y-up clip space convention.
            flags: naga::back::spv::WriterFlags::ADJUST_COORDINATE_SPACE | naga::back::spv::WriterFlags::LABEL_VARYINGS,
            ..Default::default()
        };
        let words = naga::back::spv::write_vec(&module, &info, &options, None)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let name = path.file_stem().unwrap().to_str().unwrap();
        fs::write(Path::new(&out_dir).join(format!("{name}.spv")), bytemuck_words(&words)).unwrap();
    }
}

/// Replaces each `//!use name` line with that library file, once per shader.
fn expand(source: &str, used: &mut Vec<String>) -> String {
    let mut out = String::new();
    for line in source.lines() {
        match line.strip_prefix("//!use ").map(str::trim) {
            Some(name) if used.iter().any(|u| u == name) => {}
            Some(name) => {
                used.push(name.to_owned());
                let path = format!("shaders/lib/{name}.wgsl");
                println!("cargo:rerun-if-changed={path}");
                let library = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
                out.push_str(&expand(&library, used));
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

fn bytemuck_words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}
