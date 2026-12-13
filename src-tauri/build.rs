use std::fs;
use std::path::PathBuf;

fn main() {
    bundle_embedded_i18n_packs();
    tauri_build::build();
}

/// Deterministically bundle all `../i18n/decky-packs/*.json` files into a single
/// compile-time JSON array at `$OUT_DIR/embedded_i18n_packs.json` so adding or
/// updating any dictionary pack automatically embeds offline without editing Rust code.
fn bundle_embedded_i18n_packs() {
    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"),
    );
    let packs_dir = manifest_dir.join("..").join("i18n").join("decky-packs");
    println!("cargo:rerun-if-changed={}", packs_dir.display());

    let mut json_files: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(&packs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("json"))
                    .unwrap_or(false)
            {
                println!("cargo:rerun-if-changed={}", p.display());
                json_files.push(p);
            }
        }
    }
    json_files.sort();

    let mut bundled = String::with_capacity(256 * 1024);
    bundled.push_str("[\n");
    let mut first = true;
    for path in &json_files {
        let raw = fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed to read i18n pack {}: {}", path.display(), e));
        let trimmed = raw.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        if !first {
            bundled.push_str(",\n");
        }
        first = false;
        bundled.push_str(trimmed);
    }
    bundled.push_str("\n]\n");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    let out_path = out_dir.join("embedded_i18n_packs.json");
    fs::write(&out_path, bundled.as_bytes())
        .unwrap_or_else(|e| panic!("failed to write {}: {}", out_path.display(), e));
}
