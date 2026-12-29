//! Penjaga regresi: setiap `Area`/`Window` baru di `ducad-app` harus
//! memutuskan sikapnya terhadap kunci UI (`src/ui_lock.rs`): pasang
//! `.enabled(..)`, atau daftarkan di `ALWAYS_ACTIVE` beserta alasannya.

use std::path::{Path, PathBuf};

/// Popup yang justru harus diselesaikan pengguna, atau layar penuh di atas kanvas.
const ALWAYS_ACTIVE: &[&str] = &[
    // Kotak angka / pilihan milik prompt aktif.
    "ducad-dim-angle-edit-popup",
    "ducad-dim-pill-edit-popup",
    "ducad-edge-dim-edit-popup",
    "ducad-constraint-dim-popup",
    "ducad-body-dim-edit-popup",
    "ducad-hole-ruler-edit-popup",
    "ducad-pattern-edit-popup-",
    "egui::Id::unique(id_salt)",
    "ducad-extrude-extent",
    "ducad-rename-popup-area",
    // Pilihan sumbu untuk Revolve/Pattern/Mate yang sedang dibuka.
    "ducad-datum-axis-usage",
    // Layar penuh.
    "ducad-drawing-sheet-overlay",
    "ducad-brief-studio-overlay",
    // Hanya di tes.
    "test-right-rail",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("baca folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_floating_container_declares_lock_behaviour() {
    let mut files = Vec::new();
    rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let mut violations = Vec::new();
    let mut seen = 0;
    for file in files {
        let src = std::fs::read_to_string(&file).expect("baca berkas sumber");
        let lines: Vec<&str> = src.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let t = line.trim();
            if t.starts_with("//") || !(t.contains("Area::new(") || t.contains("Window::new(")) {
                continue;
            }
            seen += 1;
            // Rantai builder sampai `.show(`.
            let mut chain = String::new();
            for l in &lines[idx..(idx + 16).min(lines.len())] {
                chain.push_str(l);
                if l.contains(".show(") {
                    break;
                }
            }
            if !chain.contains(".enabled(") && !ALWAYS_ACTIVE.iter().any(|a| chain.contains(a)) {
                violations.push(format!("{}:{}", file.display(), idx + 1));
            }
        }
    }
    assert!(seen > 40, "pemindai tidak menemukan wadah UI ({seen})");
    assert!(
        violations.is_empty(),
        "Area/Window tanpa sikap terhadap kunci UI (lihat src/ui_lock.rs):\n{}",
        violations.join("\n")
    );
}
