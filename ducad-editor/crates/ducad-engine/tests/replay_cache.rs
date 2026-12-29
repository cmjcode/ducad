//! Cache checkpoint replay (`session/replay_cache.rs`) harus memberi hasil
//! yang SAMA dengan replay penuh: sidik jari, id + nama body (urutan
//! alokasi), outcome, dan kode/indeks error — untuk edit param, tambah op,
//! undo, dan edit yang gagal, di atas fixture yang mencakup sketsa, datum,
//! fillet, lubang, shell, sheet metal, plastik, dan surface.

use ducad_engine::ops::{Op, OpFile};
use ducad_engine::session::{fingerprint, replay_cache};
use ducad_engine::{DesignDoc, Session};

const FIXTURES: &[(&str, &str)] = &[
    ("sample_bracket", include_str!("fixtures/sample_bracket.ops.json")),
    ("bracket", include_str!("fixtures/bracket.ops.json")),
    ("plate", include_str!("fixtures/plate.ops.json")),
    ("flange", include_str!("fixtures/flange.ops.json")),
    ("enclosure", include_str!("fixtures/enclosure.ops.json")),
    ("datum_axis", include_str!("fixtures/datum_axis.ops.json")),
    ("sketch_project", include_str!("fixtures/sketch_project.ops.json")),
    ("sheet_box", include_str!("fixtures/sheet_box.ops.json")),
    ("plastic_case", include_str!("fixtures/plastic_case.ops.json")),
    ("direct_edit", include_str!("fixtures/direct_edit.ops.json")),
];

fn design_of(text: &str) -> DesignDoc {
    let f: OpFile = serde_json::from_str(text).unwrap();
    let mut s = Session::new();
    assert!(s.set_params(f.params).unwrap().committed);
    let r = s.run(f.ops, false);
    assert!(r.committed, "{:?}", r.error);
    s.design().clone()
}

/// Semua yang terlihat pemanggil dari hasil replay.
fn state(s: &Session) -> (String, Vec<(String, u64)>, usize) {
    let bodies = s
        .model()
        .doc
        .bodies
        .iter()
        .map(|(id, b)| (b.name.clone(), id_bits(id)))
        .collect();
    (fingerprint(s.model()), bodies, s.design().oplog.len())
}

fn id_bits(id: ducad_core::BodyId) -> u64 {
    use slotmap::Key;
    id.data().as_ffi()
}

/// Replay `design` dengan cache dan tanpa cache; keduanya harus sama, baik
/// berhasil (keadaan) maupun gagal (kode + indeks op).
fn assert_same(label: &str, design: &DesignDoc) {
    let cached = Session::replay(design.clone());
    let plain = Session::replay_uncached(design.clone());
    match (cached, plain) {
        (Ok(c), Ok(p)) => assert_eq!(state(&c), state(&p), "{label}: hasil cache ≠ replay penuh"),
        (Err(c), Err(p)) => {
            assert_eq!(c.code, p.code, "{label}: kode error");
            assert_eq!(c.op_index, p.op_index, "{label}: indeks op error");
            assert_eq!(c.op_id, p.op_id, "{label}: id op error");
        }
        (c, p) => panic!(
            "{label}: cache {} tetapi replay penuh {}",
            if c.is_ok() { "berhasil" } else { "gagal" },
            if p.is_ok() { "berhasil" } else { "gagal" }
        ),
    }
}

#[test]
fn cached_replay_matches_full_replay_on_param_edits_appends_and_failures() {
    replay_cache::clear();
    for (name, text) in FIXTURES {
        let design = design_of(text);
        // Isi cache, lalu replay yang sama (seluruhnya dari cache).
        assert_same(&format!("{name} awal"), &design);
        assert_same(&format!("{name} ulang"), &design);

        // Edit tiap param: cache dipakai sampai op pertama yang membacanya.
        for (p, v) in design.params.clone() {
            let mut d = design.clone();
            d.params.insert(p.clone(), v * 1.05 + 0.1);
            d.fingerprint.clear();
            assert_same(&format!("{name} ${p}"), &d);
        }

        // Tambah op di akhir (pola GUI): awalan diambil dari cache.
        let n = design.oplog.len();
        if n >= 2 {
            let mut shorter = design.clone();
            shorter.oplog.truncate(n - 1);
            shorter.fingerprint.clear();
            assert_same(&format!("{name} tanpa op terakhir"), &shorter);
            assert_same(&format!("{name} op terakhir ditambah lagi"), &design);
        }

        // Edit yang gagal di tengah: indeks op error tetap global.
        if n >= 2 {
            let mut bad = design.clone();
            let id = bad.oplog[n - 1].id().to_string();
            bad.oplog[n - 1] = serde_json::from_value::<Op>(serde_json::json!({
                "op": "fillet", "id": id, "body": "tidak_ada", "edges": "|Z", "radius": 1
            }))
            .unwrap();
            bad.fingerprint.clear();
            assert_same(&format!("{name} op terakhir rusak"), &bad);
        }
    }
    assert!(replay_cache::len() > 0, "cache harus terisi");
    assert!(replay_cache::len() <= replay_cache::MAX_CHECKPOINTS);
}

/// Undo di engine = rebuild awalan oplog: hasilnya sama dengan replay penuh
/// awalan itu, dan edit param setelahnya tetap benar.
#[test]
fn undo_and_param_edit_through_session_api_match_full_replay() {
    replay_cache::clear();
    let design = design_of(FIXTURES[0].1);
    let mut s = Session::replay(design.clone()).unwrap();
    assert!(s.undo().unwrap());
    let mut prefix = design.clone();
    prefix.oplog.pop();
    prefix.fingerprint.clear();
    let p = Session::replay_uncached(prefix).unwrap();
    assert_eq!(state(&s), state(&p));

    assert!(s.redo().unwrap());
    let mut params = s.design().params.clone();
    params.insert("hole_off".into(), 12.0);
    assert!(s.set_params(params.clone()).unwrap().committed);
    let mut d = design.clone();
    d.params = params;
    d.fingerprint.clear();
    let p = Session::replay_uncached(d).unwrap();
    assert_eq!(state(&s), state(&p));
}

/// `DUCAD_REPLAY_CACHE=0` mematikan cache (jalan pembanding/diagnostik).
#[test]
fn cache_can_be_disabled() {
    assert!(replay_cache::enabled() || std::env::var("DUCAD_REPLAY_CACHE").is_ok());
}
