//! Fase 0 PLAN_GERBANG_VERIFIKASI: ukur seberapa baik kernel membaca STEP
//! dari CAD lain. Satu berkas per proses (pemanggil memberi batas waktu),
//! keluaran satu baris JSON.
//!
//! ```sh
//! cargo run --release -p ducad-kernel --example step_probe -- FILE.stp
//! ```

use std::time::Instant;

use ducad_kernel::{enumerate_faces, KernelShape, SurfaceKind};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: step_probe FILE.stp");
        std::process::exit(2);
    };
    let t0 = Instant::now();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!(
                "{}",
                serde_json(&path, "io_error", &e.to_string(), 0.0, &[])
            );
            return;
        }
    };
    let res = std::panic::catch_unwind(|| KernelShape::step_bodies(&text));
    let secs = t0.elapsed().as_secs_f64();
    let imp = match res {
        Ok(Ok(i)) => i,
        Ok(Err(e)) => {
            println!(
                "{}",
                serde_json(&path, "read_error", &format!("{e:#}"), secs, &[])
            );
            return;
        }
        Err(_) => {
            println!("{}", serde_json(&path, "panic", "", secs, &[]));
            return;
        }
    };
    let mut solids = Vec::new();
    for s in &imp.solids {
        let valid = s.shape.is_valid();
        let vol = s.shape.volume();
        let faces = enumerate_faces(&s.shape);
        let cyl = faces
            .iter()
            .filter(|f| matches!(f.kind, SurfaceKind::Cylinder))
            .count();
        let other = faces
            .iter()
            .filter(|f| !matches!(f.kind, SurfaceKind::Plane | SurfaceKind::Cylinder))
            .count();
        let bb = s.shape.bounding_box();
        solids.push(format!(
            "{{\"name\":{:?},\"faceted\":{},\"valid\":{},\"volume\":{:.4},\"faces\":{},\"cyl\":{},\"other\":{},\"bbox\":{:?}}}",
            s.name, s.faceted, valid, vol, faces.len(), cyl, other, bb
        ));
    }
    let total = t0.elapsed().as_secs_f64();
    println!(
        "{{\"file\":{:?},\"status\":\"read\",\"schema\":{:?},\"system\":{:?},\"read_s\":{:.2},\"total_s\":{:.2},\"warnings\":{},\"warning_sample\":{:?},\"solids\":[{}]}}",
        path,
        imp.schema,
        imp.system,
        secs,
        total,
        imp.warnings.len(),
        imp.warnings.iter().take(3).collect::<Vec<_>>(),
        solids.join(",")
    );
}

fn serde_json(path: &str, status: &str, err: &str, secs: f64, _x: &[()]) -> String {
    format!("{{\"file\":{path:?},\"status\":{status:?},\"error\":{err:?},\"read_s\":{secs:.2}}}")
}
