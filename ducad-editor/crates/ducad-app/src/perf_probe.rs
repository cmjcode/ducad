//! Angka dasar performa per frame, tanpa GPU dan tanpa perangkat.
//!
//! `cargo test -p ducad-app --lib perf_probe -- --ignored --nocapture`.
//! Hasil dan cara membacanya ada di `docs/PERF_BASELINE.md`.

use std::time::Instant;

use eframe::egui;

use crate::app::DuCADApp;
use crate::test_rig::Rig;

/// Kisi `n × n` silinder berbeda ukuran (tiap body punya mesh sendiri).
fn model(n: usize) -> DuCADApp {
    let mut app = DuCADApp::new_for_test();
    for i in 0..n * n {
        let (x, y) = ((i % n) as f64 * 30.0, (i / n) as f64 * 30.0);
        let r = 5.0 + i as f64 * 0.01;
        app.create_primitive(ducad_ui::PrimitiveKind::Cylinder, [r, r, 20.0], [x, y, 0.0], true);
    }
    app.is_sketching = false;
    app.selected_bodies.clear();
    app.active_face = None;
    app
}

fn median_ms(mut f: impl FnMut()) -> f64 {
    let mut ms: Vec<f64> = (0..41)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    ms[20]
}

/// Frame berulang untuk profiler: `sample <pid>` selama tes ini berjalan.
#[test]
#[ignore = "untuk profiler"]
fn perf_spin() {
    let mut app = model(12);
    if std::env::var_os("DUCAD_PROBE_SELECT").is_some() {
        app.selected_bodies = app.model.geometry.iter().map(|(b, _)| b).collect();
    }
    let mut rig = Rig::new(app);
    println!("siap");
    let t = Instant::now();
    while t.elapsed().as_secs() < 8 {
        rig.step(vec![]);
    }
}

#[test]
#[ignore = "pengukuran, bukan pemeriksaan"]
fn perf_probe() {
    for n in [1, 5, 12] {
        let app = model(n);
        let triangles: usize =
            app.model.geometry.iter().map(|(_, g)| g.mesh.indices.len() / 3).sum();
        let edges: usize = app.model.geometry.iter().map(|(_, g)| g.edge_lines.len()).sum();
        println!("== {} body, {triangles} segitiga, {edges} ruas tepi", n * n);
        println!("garis tepi bodi   {:8.3} ms", median_ms(|| drop(app.build_body_edge_lines())));
        println!("instance bodi     {:8.3} ms", median_ms(|| drop(app.build_instanced_bodies())));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1194.0, 834.0));
        let mut rig = Rig::with_screen(app, screen);
        println!("frame utuh, diam  {:8.3} ms", median_ms(|| rig.step(vec![])));
        rig.app.selected_bodies = rig.app.model.geometry.iter().map(|(b, _)| b).collect();
        println!("mesh terpilih     {:8.3} ms", median_ms(|| drop(rig.app.build_combined_body_mesh())));
        println!("frame, semua dipilih {:5.3} ms", median_ms(|| rig.step(vec![])));
    }
}
