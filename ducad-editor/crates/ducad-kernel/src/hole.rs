//! Generator fitur lubang (Hole Wizard) dan operasi Boolean pemotongan lubang pada solid 3D.
//!
//! Menghasilkan geometri solid pemotong berpenampang silinder bertingkat/tirus/kerucut
//! sesuai standar ISO baut metrik (Counterbore, Countersink, Tapped, Simple) dan memotongkannya
//! ke dalam solid target via Boolean Subtraction.

use anyhow::{bail, Result};
use ducad_core::hole::{HoleKind, HoleSpec};
use glam::dvec3;

use crate::csg::{revolve_profile, subtract};
use crate::profile::{Profile, ProfileSegment};
use crate::shape::{transform_shape, KernelShape};

/// Buat solid B-rep pemotong lubang (*hole cutter tool*) yang sudah diposisikan
/// dan diorientasikan pada titik `position` (x, y, z) dengan vektor normal keluar `normal` (nx, ny, nz).
pub fn create_hole_cutter(
    spec: &HoleSpec,
    position: (f64, f64, f64),
    normal: (f64, f64, f64),
) -> Result<KernelShape> {
    let norm_len = (normal.0 * normal.0 + normal.1 * normal.1 + normal.2 * normal.2).sqrt();
    if norm_len < 1e-9 {
        bail!("vektor normal face tidak valid (panjang mendekati nol)");
    }
    let norm = (
        normal.0 / norm_len,
        normal.1 / norm_len,
        normal.2 / norm_len,
    );

    let r_main = (spec.diameter / 2.0).max(0.05);
    let depth = if spec.is_through {
        spec.depth.max(500.0)
    } else {
        spec.depth.max(0.1)
    };

    // Ekstensi aman ke atas permukaan (z_top > 0) agar Boolean cut tidak coplanar pada face masuk
    let z_top = 0.5_f64;

    let mut pts: Vec<(f64, f64)> = Vec::new();

    match spec.kind {
        HoleKind::Simple => {
            pts.push((0.0, z_top));
            pts.push((r_main, z_top));
            pts.push((r_main, -depth));
            if spec.has_drill_tip && !spec.is_through {
                let tip_h = r_main / 59.0_f64.to_radians().tan();
                pts.push((0.0, -depth - tip_h));
            } else {
                pts.push((0.0, -depth));
            }
        }
        HoleKind::Counterbore => {
            let r_cb = (spec.counterbore_diameter / 2.0).max(r_main + 0.05);
            let t_cb = spec.counterbore_depth.clamp(0.01, (depth - 0.01).max(0.02));
            pts.push((0.0, z_top));
            pts.push((r_cb, z_top));
            pts.push((r_cb, -t_cb));
            pts.push((r_main, -t_cb));
            pts.push((r_main, -depth));
            if spec.has_drill_tip && !spec.is_through {
                let tip_h = r_main / 59.0_f64.to_radians().tan();
                pts.push((0.0, -depth - tip_h));
            } else {
                pts.push((0.0, -depth));
            }
        }
        HoleKind::Countersink => {
            let r_cs = (spec.countersink_diameter / 2.0).max(r_main + 0.05);
            let angle_rad = (spec.countersink_angle_deg / 2.0)
                .to_radians()
                .clamp(10.0_f64.to_radians(), 85.0_f64.to_radians());
            let h_cs = (r_cs - r_main) / angle_rad.tan();
            let h_cs = h_cs.min((depth - 0.01).max(0.02));
            let r_top = r_cs + z_top * angle_rad.tan();

            pts.push((0.0, z_top));
            pts.push((r_top, z_top));
            pts.push((r_cs, 0.0));
            pts.push((r_main, -h_cs));
            pts.push((r_main, -depth));
            if spec.has_drill_tip && !spec.is_through {
                let tip_h = r_main / 59.0_f64.to_radians().tan();
                pts.push((0.0, -depth - tip_h));
            } else {
                pts.push((0.0, -depth));
            }
        }
        HoleKind::Tapped => {
            let (d_nom, _, _, _, _, _, _) = spec.thread_size.standard_params();
            let r_nom = (d_nom / 2.0).max(r_main);
            let chamfer_h = (r_nom - r_main).max(0.0);
            let r_top = r_nom + z_top;

            pts.push((0.0, z_top));
            pts.push((r_top, z_top));
            pts.push((r_nom, 0.0));
            if chamfer_h > 1e-4 {
                pts.push((r_main, -chamfer_h));
            }
            pts.push((r_main, -depth));
            if spec.has_drill_tip && !spec.is_through {
                let tip_h = r_main / 59.0_f64.to_radians().tan();
                pts.push((0.0, -depth - tip_h));
            } else {
                pts.push((0.0, -depth));
            }
        }
    }

    if pts.len() < 3 {
        bail!("titik profil lubang tidak mencukupi");
    }

    let mut segments = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let next_i = (i + 1) % pts.len();
        segments.push(ProfileSegment::Line {
            start: pts[i],
            end: pts[next_i],
        });
    }

    let profile = Profile::Loop(segments);

    // Revolve profil sekeliling sumbu Y (X=0) 360°
    let raw_cutter = revolve_profile(&profile, (0.0, 0.0), (0.0, 1.0), None)?;

    // Arah default cutter di ruang lokal adalah sepanjang sumbu -Y: (0, -1, 0)
    let u_local = dvec3(0.0, -1.0, 0.0);
    // Arah target pengeboran adalah masuk ke dalam bodi: -norm
    let v_target = dvec3(-norm.0, -norm.1, -norm.2);

    let dot = u_local.dot(v_target).clamp(-1.0, 1.0);
    let cross = u_local.cross(v_target);
    let angle_rad = dot.acos();

    let (rot_axis, rot_angle) = if angle_rad.abs() < 1e-6 {
        ((0.0, 1.0, 0.0), 0.0)
    } else if (angle_rad - std::f64::consts::PI).abs() < 1e-6 {
        ((1.0, 0.0, 0.0), std::f64::consts::PI)
    } else {
        let norm_cross = cross.normalize();
        ((norm_cross.x, norm_cross.y, norm_cross.z), angle_rad)
    };

    let transformed_cutter = transform_shape(
        &raw_cutter,
        position,
        (0.0, 0.0, 0.0),
        rot_axis,
        rot_angle,
    )?;

    Ok(transformed_cutter)
}

/// Jari-jari terbesar profil pemotong `spec` (kepala counterbore/countersink,
/// chamfer masuk tap, atau bor), termasuk ekstensi `z_top` di atas face.
fn cutter_max_radius(spec: &HoleSpec) -> f64 {
    let r_main = (spec.diameter / 2.0).max(0.05);
    let z_top = 0.5_f64;
    match spec.kind {
        HoleKind::Simple => r_main,
        HoleKind::Counterbore => (spec.counterbore_diameter / 2.0).max(r_main + 0.05),
        HoleKind::Countersink => {
            let r_cs = (spec.countersink_diameter / 2.0).max(r_main + 0.05);
            let angle_rad = (spec.countersink_angle_deg / 2.0)
                .to_radians()
                .clamp(10.0_f64.to_radians(), 85.0_f64.to_radians());
            r_cs + z_top * angle_rad.tan()
        }
        HoleKind::Tapped => {
            let (d_nom, _, _, _, _, _, _) = spec.thread_size.standard_params();
            (d_nom / 2.0).max(r_main) + z_top
        }
    }
}

/// Pemotong `spec` di `positions` (sumbu sejajar `normal`) tidak saling
/// menyentuh: jarak antarsumbu > dua kali jari-jari terbesar profil.
fn cutters_are_disjoint(
    spec: &HoleSpec,
    positions: &[(f64, f64, f64)],
    normal: (f64, f64, f64),
) -> bool {
    let n = dvec3(normal.0, normal.1, normal.2);
    if n.length() < 1e-9 {
        return false;
    }
    let n = n.normalize();
    let min_gap = 2.0 * cutter_max_radius(spec) + 1e-6;
    let pts: Vec<_> = positions.iter().map(|p| dvec3(p.0, p.1, p.2)).collect();
    pts.iter().enumerate().all(|(i, a)| {
        pts[i + 1..].iter().all(|b| {
            let d = *b - *a;
            (d - n * d.dot(n)).length() > min_gap
        })
    })
}

/// Terapkan operasi pembuatan lubang (*Hole Wizard*) pada solid `target_shape`.
/// Memotong geometri solid menggunakan Boolean Subtraction.
pub fn apply_hole(
    target_shape: &KernelShape,
    spec: &HoleSpec,
    position: (f64, f64, f64),
    normal: (f64, f64, f64),
) -> Result<KernelShape> {
    let cutter = create_hole_cutter(spec, position, normal)?;
    subtract(target_shape, &cutter)
}

/// Lubang yang sama di beberapa `positions` (normal keluar sama).
///
/// Backend truck: semua pemotong digabung (tanpa boolean — mereka terpisah)
/// lalu dikurangkan SEKALI; boolean truck pada body kompleks (blend fillet)
/// mahal per panggilan (PLAN_MIGRASI_TRUCK R7). Pemotong yang saling
/// bersentuhan memotong satu per satu.
pub fn apply_holes(
    target_shape: &KernelShape,
    spec: &HoleSpec,
    positions: &[(f64, f64, f64)],
    normal: (f64, f64, f64),
) -> Result<KernelShape> {
    if positions.is_empty() {
        bail!("posisi lubang tidak boleh kosong");
    }
    // Gabungan sah hanya bila pemotong tidak saling tumpang tindih. Semua
    // pemotong berbagi spec dan arah, jadi cukup bandingkan jarak antarsumbu
    // dengan diameter terbesar profil — dulu dicek lewat volume gabungan vs
    // jumlah volume pemotong, yang masing-masing butuh tesselasi halus
    // `measure` (±8 % waktu op `hole` pada bracket contoh).
    if positions.len() > 1 && cutters_are_disjoint(spec, positions, normal) {
        let cutters = positions
            .iter()
            .map(|p| create_hole_cutter(spec, *p, normal))
            .collect::<Result<Vec<_>>>()?;
        let refs: Vec<&KernelShape> = cutters.iter().collect();
        if let Ok(tool) = crate::shape::make_compound(&refs) {
            return subtract(target_shape, &tool);
        }
    }
    let mut current: Option<KernelShape> = None;
    for p in positions {
        let base = current.as_ref().unwrap_or(target_shape);
        current = Some(apply_hole(base, spec, *p, normal)?);
    }
    current.ok_or_else(|| anyhow::anyhow!("posisi lubang tidak boleh kosong"))
}

#[cfg(test)]
mod disjoint_tests {
    use super::*;

    fn spec(kind: HoleKind) -> HoleSpec {
        HoleSpec {
            kind,
            diameter: 5.5,
            counterbore_diameter: 10.0,
            countersink_diameter: 11.0,
            ..HoleSpec::default()
        }
    }

    #[test]
    fn disjoint_check_uses_largest_profile_radius() {
        let z = (0.0, 0.0, 1.0);
        let far = [(0.0, 0.0, 0.0), (20.0, 0.0, 0.0)];
        let near = [(0.0, 0.0, 0.0), (8.0, 0.0, 0.0)];
        assert!(cutters_are_disjoint(&spec(HoleKind::Simple), &far, z));
        assert!(cutters_are_disjoint(&spec(HoleKind::Simple), &near, z), "Ø5,5 berjarak 8 mm");
        assert!(
            !cutters_are_disjoint(&spec(HoleKind::Counterbore), &near, z),
            "kepala Ø10 berjarak 8 mm saling memotong"
        );
        // Jarak sepanjang sumbu tidak memisahkan pemotong yang sesumbu.
        assert!(!cutters_are_disjoint(&spec(HoleKind::Simple), &[(0.0, 0.0, 0.0), (0.0, 0.0, 30.0)], z));
    }

    /// Hasil jalur gabungan sama dengan memotong satu per satu.
    #[test]
    fn batched_holes_match_sequential_cut() {
        let block = crate::make_box(40.0, 20.0, 10.0, false).unwrap();
        let s = spec(HoleKind::Counterbore);
        let pts = [(10.0, 10.0, 10.0), (30.0, 10.0, 10.0)];
        let batched = apply_holes(&block, &s, &pts, (0.0, 0.0, 1.0)).unwrap();
        let mut seq = apply_hole(&block, &s, pts[0], (0.0, 0.0, 1.0)).unwrap();
        seq = apply_hole(&seq, &s, pts[1], (0.0, 0.0, 1.0)).unwrap();
        let (vb, vs) = (batched.volume(), seq.volume());
        assert!((vb - vs).abs() <= 1e-4 * vs, "{vb} vs {vs}");
        assert!(batched.is_valid());
    }
}
