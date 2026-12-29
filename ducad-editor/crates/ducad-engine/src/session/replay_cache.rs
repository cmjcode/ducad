//! Cache checkpoint replay oplog.
//!
//! Setiap edit parametrik (set param, ganti/hapus/tambah op, undo) membangun
//! ulang sesi dari nol lewat [`super::Session::rebuild_with`]. Pada part yang
//! berisi lubang/boolean di atas body berfillet, satu replay ±1 s (bracket
//! contoh, `docs/BASELINE_DESIGNER_UX.md` B0-7), sehingga setiap klik
//! pemodelan GUI setelah dua lubang membayar ±1 s walau op-nya sendiri murah.
//!
//! Cache ini menyimpan salinan sesi setelah op ke-`i` (checkpoint), dikunci
//! hash berantai atas semua yang dibaca op `0..=i`:
//!
//! - body dasar (`base_bodies`) dan `checks` (op plastik membaca default dari
//!   `checks`, lihat `session/direct.rs`);
//! - JSON setiap op, status suppress-nya, dan NILAI param yang dirujuknya
//!   (`$nama` di dalam op — satu-satunya jalan op membaca `params`).
//!
//! Replay berikutnya melompat ke checkpoint terdalam yang kuncinya sama, lalu
//! hanya menjalankan sisa op. Mengubah param yang hanya dipakai op hilir,
//! menambah op di akhir, atau undo, tidak lagi mengulang op mahal di hulu.
//!
//! Kebenaran: hasilnya identik dengan replay penuh (id body, sidik jari,
//! outcome) — diuji `tests/replay_cache.rs` atas seluruh fixture. Matikan
//! dengan `DUCAD_REPLAY_CACHE=0` untuk membandingkan.
//!
//! Cache per thread (tanpa kunci), maksimal [`MAX_CHECKPOINTS`] entri, entri
//! yang paling lama tidak dipakai dibuang lebih dulu.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use ducad_sketch::SketchSet;

use super::{DesignDoc, OpOutcome, SessionMeta};
use crate::model::ModelDoc;
use crate::ops::{Op, Params};

/// Jumlah checkpoint yang disimpan (semua dokumen di thread ini).
pub const MAX_CHECKPOINTS: usize = 24;

/// Checkpoint diambil setelah op yang membuat total waktu sejak checkpoint
/// sebelumnya melewati ambang ini, dan selalu setelah op terakhir. Op murah
/// (sketsa, extrude polos) tidak perlu checkpoint sendiri: mengulangnya dari
/// checkpoint sebelumnya hampir gratis.
pub const SNAPSHOT_AFTER: Duration = Duration::from_millis(15);

/// Keadaan sesi setelah `ops_done` op pertama.
pub(super) struct Checkpoint {
    pub ops_done: usize,
    pub model: ModelDoc,
    pub sketches: SketchSet,
    /// `meta.design` di sini tidak dipakai saat dipulihkan (design pemanggil
    /// yang menang, dengan oplog = awalan); field lain dipulihkan apa adanya.
    pub meta: SessionMeta,
    /// Outcome op `0..ops_done` dengan `op_index` global.
    pub outcomes: Vec<OpOutcome>,
}

struct Entry {
    key: u64,
    last_used: u64,
    cp: Checkpoint,
}

#[derive(Default)]
struct Cache {
    entries: Vec<Entry>,
    clock: u64,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

/// Cache aktif kecuali `DUCAD_REPLAY_CACHE=0`.
pub fn enabled() -> bool {
    !matches!(std::env::var("DUCAD_REPLAY_CACHE").as_deref(), Ok("0") | Ok("off"))
}

/// Kosongkan cache thread ini (tes, atau saat memori perlu dilepas).
pub fn clear() {
    CACHE.with(|c| c.borrow_mut().entries.clear());
}

/// Jumlah checkpoint tersimpan di thread ini (tes/diagnostik).
pub fn len() -> usize {
    CACHE.with(|c| c.borrow().entries.len())
}

/// Nama param yang dirujuk `$nama` di dalam teks JSON sebuah op.
fn referenced_params(json: &str) -> BTreeSet<&str> {
    let bytes = json.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j > start {
                out.insert(&json[start..j]);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// `keys[i]` = kunci keadaan setelah op `0..=i` dari `ops`, untuk `design`
/// (oplog `design` diabaikan: yang dipakai `ops`).
pub(super) fn chain_keys(design: &DesignDoc, ops: &[Op]) -> Vec<u64> {
    let params: Params = design.effective_params();
    let mut h = DefaultHasher::new();
    "ducad-replay-v1".hash(&mut h);
    serde_json::to_string(&design.base_bodies).unwrap_or_default().hash(&mut h);
    serde_json::to_string(&design.checks).unwrap_or_default().hash(&mut h);
    let mut prev = h.finish();
    ops.iter()
        .map(|op| {
            let json = serde_json::to_string(op).unwrap_or_default();
            let mut h = DefaultHasher::new();
            prev.hash(&mut h);
            json.hash(&mut h);
            design.is_suppressed(op.id()).hash(&mut h);
            for name in referenced_params(&json) {
                name.hash(&mut h);
                params.get(name).map(|v| v.to_bits()).hash(&mut h);
            }
            prev = h.finish();
            prev
        })
        .collect()
}

/// Checkpoint terdalam yang cocok dengan awalan `keys`: (jumlah op, salinan).
pub(super) fn lookup(keys: &[u64]) -> Option<Checkpoint> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.clock += 1;
        let now = c.clock;
        // Kunci berantai: kunci ke-i hanya sama bila seluruh awalan sama.
        let (pos, depth) = c
            .entries
            .iter()
            .enumerate()
            .filter_map(|(pos, e)| {
                let depth = e.cp.ops_done;
                (depth >= 1 && keys.get(depth - 1) == Some(&e.key)).then_some((pos, depth))
            })
            .max_by_key(|(_, depth)| *depth)?;
        let _ = depth;
        let e = &mut c.entries[pos];
        e.last_used = now;
        Some(Checkpoint {
            ops_done: e.cp.ops_done,
            model: e.cp.model.snapshot(),
            sketches: e.cp.sketches.clone_without_undo(),
            meta: e.cp.meta.clone(),
            outcomes: e.cp.outcomes.clone(),
        })
    })
}

/// Simpan checkpoint dengan kunci `key` (kunci keadaan setelah
/// `cp.ops_done` op).
pub(super) fn store(key: u64, cp: Checkpoint) {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.clock += 1;
        let now = c.clock;
        if let Some(e) = c.entries.iter_mut().find(|e| e.key == key) {
            e.last_used = now;
            return;
        }
        if c.entries.len() >= MAX_CHECKPOINTS {
            if let Some(oldest) = c
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(i, _)| i)
            {
                c.entries.swap_remove(oldest);
            }
        }
        c.entries.push(Entry {
            key,
            last_used: now,
            cp,
        });
    })
}

/// Kunci yang sudah tersimpan (agar pemanggil tidak menyalin ulang keadaan
/// yang sama).
pub(super) fn contains(key: u64) -> bool {
    CACHE.with(|c| c.borrow().entries.iter().any(|e| e.key == key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_dollar_params_in_op_json() {
        let refs = referenced_params(r#"{"distance":"$len","at":["$t + ($base - $t)/2","-$hole_off",0],"note":"$"}"#);
        assert_eq!(refs.into_iter().collect::<Vec<_>>(), ["base", "hole_off", "len", "t"]);
    }

    #[test]
    fn key_changes_only_from_the_op_that_reads_a_changed_param() {
        let ops: Vec<Op> = serde_json::from_value(serde_json::json!([
            {"op":"primitive","id":"a","shape":{"box":{"size":[10,10,"$h"]}}},
            {"op":"primitive","id":"b","shape":{"box":{"size":["$w",5,5]}}}
        ]))
        .unwrap();
        let mut d = DesignDoc::default();
        d.params.insert("h".into(), 3.0);
        d.params.insert("w".into(), 4.0);
        let k1 = chain_keys(&d, &ops);
        d.params.insert("w".into(), 9.0);
        let k2 = chain_keys(&d, &ops);
        assert_eq!(k1[0], k2[0], "op pertama tidak membaca $w");
        assert_ne!(k1[1], k2[1]);
        d.params.insert("h".into(), 1.0);
        let k3 = chain_keys(&d, &ops);
        assert_ne!(k3[0], k2[0]);
        assert_ne!(k3[1], k2[1], "kunci berantai: perubahan hulu menjalar ke hilir");
        d.suppressed.push("b".into());
        assert_ne!(chain_keys(&d, &ops)[1], k3[1], "suppress ikut kunci");
    }
}
