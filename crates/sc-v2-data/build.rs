use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn collect_files(root: &Path, dir: &Path, ext: &str, out: &mut BTreeSet<String>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, ext, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            println!("cargo:rerun-if-changed={}", path.display());
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                out.insert(rel_str);
            }
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .join("../..")
        .canonicalize()
        .expect("repo root canonicalize");
    let data_v2 = repo_root.join("data/v2");
    let scripts_v2 = repo_root.join("scripts/v2");

    let mut json_files = BTreeSet::new();
    let mut lua_files = BTreeSet::new();
    collect_files(&data_v2, &data_v2, "json", &mut json_files);
    collect_files(&scripts_v2, &scripts_v2, "lua", &mut lua_files);
    lua_files.remove("types.lua");

    let mut code = String::new();
    code.push_str("pub const EMBEDDED_BASE_JSON: &[(&str, &str)] = &[\n");
    for rel in &json_files {
        let abs = data_v2.join(rel).to_string_lossy().replace('\\', "/");
        code.push_str(&format!("    ({rel:?}, include_str!({abs:?})),\n"));
    }
    code.push_str("];\n\n");

    code.push_str("pub const EMBEDDED_BASE_LUA: &[(&str, &str)] = &[\n");
    for rel in &lua_files {
        let abs = scripts_v2.join(rel).to_string_lossy().replace('\\', "/");
        code.push_str(&format!("    ({rel:?}, include_str!({abs:?})),\n"));
    }
    code.push_str("];\n");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("embedded_v2_bundle.rs"), code).expect("write embedded_v2_bundle.rs");
}
