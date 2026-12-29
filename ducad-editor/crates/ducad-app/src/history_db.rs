//! Manajemen Penyimpanan SQLite untuk Riwayat Aktivitas Pengguna.
//! Menyimpan log aktivitas beserta snapshot dokumen (JSON) untuk fitur time-travel restore.
//!
//! Riwayat dikunci per dokumen (`doc_key`): berkas yang disimpan memakai
//! `file:<path kanonik>`, dokumen yang belum disimpan memakai
//! `untitled:<sesi>:<n>`. Riwayat berkas bertahan setelah aplikasi ditutup dan
//! dibuka lagi (cabang ikut bertahan); riwayat dokumen tanpa nama dari sesi
//! lama dibuang saat start karena tidak ada berkas yang bisa merujuknya.

use std::path::PathBuf;
use chrono::Local;
use rusqlite::{params, Connection};
use ducad_ui::{ActivityItemInfo, ActivityKindUi};

pub struct HistoryDb {
    conn: Option<Connection>,
    /// Kunci dokumen aktif; semua baca/tulis dibatasi ke kunci ini.
    doc_key: String,
    /// Penghitung dokumen tanpa nama di sesi ini (`untitled:<sesi>:<n>`).
    untitled_counter: u32,
    #[allow(dead_code)]
    db_path: PathBuf,
    /// Cabang aktif tempat entri baru dicatat (default `"main"`).
    branch: String,
    /// Titik cabang untuk entri PERTAMA di cabang yang baru dibuat.
    pending_parent: Option<i64>,
}

/// Nama cabang utama.
pub const MAIN_BRANCH: &str = "main";

/// Entri terbaru yang disimpan per dokumen (titik cabang tidak ikut dihitung).
pub const MAX_PER_DOCUMENT: i64 = 100;

/// Batas keras seluruh basis data, agar snapshot dari banyak berkas tidak
/// membuat `ducad_history.db` tumbuh tanpa batas.
pub const MAX_TOTAL: i64 = 2000;

const UNTITLED_PREFIX: &str = "untitled:";

/// Kunci riwayat untuk berkas di `path` (kanonik bila berkasnya ada).
pub fn file_key(path: &std::path::Path) -> String {
    let p = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!("file:{}", p.display())
}

/// Migrasi skema (idempoten): kolom yang sudah ada membuat `ALTER` gagal dan
/// kegagalan itu memang diabaikan — pola yang sama dengan kolom `snapshot`.
fn migrate(c: &Connection) {
    let _ = c.execute("ALTER TABLE activity_log ADD COLUMN snapshot TEXT", []);
    let _ = c.execute("ALTER TABLE activity_log ADD COLUMN parent_id INTEGER", []);
    let _ = c.execute(
        "ALTER TABLE activity_log ADD COLUMN branch TEXT NOT NULL DEFAULT 'main'",
        [],
    );
    // Baris versi lama (sebelum riwayat per dokumen) tidak tahu dokumennya:
    // kunci kosong, tidak pernah tampil, dan terpangkas oleh `MAX_TOTAL`.
    let _ = c.execute(
        "ALTER TABLE activity_log ADD COLUMN doc_key TEXT NOT NULL DEFAULT ''",
        [],
    );
    let _ = c.execute(
        "CREATE INDEX IF NOT EXISTS activity_log_doc ON activity_log (doc_key, id)",
        [],
    );
}

fn untitled_key(n: u32) -> String {
    format!("{UNTITLED_PREFIX}{}:{n}", crate::recovery::session_key())
}

impl Default for HistoryDb {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryDb {
    pub fn new() -> Self {
        let path = Self::resolve_db_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let conn = match Connection::open(&path) {
            Ok(c) => {
                let init_sql = "
                    CREATE TABLE IF NOT EXISTS activity_log (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        timestamp TEXT NOT NULL,
                        kind TEXT NOT NULL,
                        action TEXT NOT NULL,
                        details TEXT NOT NULL,
                        snapshot TEXT
                    );
                ";
                if let Err(e) = c.execute(init_sql, []) {
                    log::error!("Gagal inisialisasi tabel SQLite activity_log: {}", e);
                }
                // Migrasi kolom (snapshot, parent_id, branch) pada tabel versi lama.
                migrate(&c);
                Some(c)
            }
            Err(e) => {
                log::error!("Gagal membuka database SQLite di {:?}: {}", path, e);
                None
            }
        };

        Self::with_conn(conn, path)
    }

    fn with_conn(conn: Option<Connection>, db_path: PathBuf) -> Self {
        Self {
            conn,
            doc_key: untitled_key(1),
            untitled_counter: 1,
            db_path,
            branch: MAIN_BRANCH.to_string(),
            pending_parent: None,
        }
    }

    /// Kunci dokumen aktif.
    pub fn doc_key(&self) -> &str {
        &self.doc_key
    }

    /// Pindah ke riwayat dokumen `key` (berkas yang baru dibuka). Cabang aktif
    /// kembali ke cabang entri terakhir dokumen itu, atau `main`.
    pub fn set_document(&mut self, key: String) {
        self.doc_key = key;
        self.pending_parent = None;
        self.branch = self
            .conn
            .as_ref()
            .and_then(|c| {
                c.query_row(
                    "SELECT branch FROM activity_log WHERE doc_key = ?1 ORDER BY id DESC LIMIT 1",
                    params![self.doc_key],
                    |r| r.get::<_, String>(0),
                )
                .ok()
            })
            .unwrap_or_else(|| MAIN_BRANCH.to_string());
    }

    /// Dokumen baru tanpa nama: riwayat kosong dengan kunci sesi yang baru.
    pub fn new_untitled(&mut self) {
        self.untitled_counter += 1;
        self.set_document(untitled_key(self.untitled_counter));
    }

    /// Dokumen aktif disimpan ke `key`. Dokumen tanpa nama membawa riwayatnya
    /// ke berkas itu; "Simpan Sebagai" dari berkas lain tidak memindahkan
    /// riwayat berkas asal (berkas baru mulai dengan riwayat sendiri).
    pub fn adopt_document(&mut self, key: String) {
        if key == self.doc_key {
            return;
        }
        if self.doc_key.starts_with(UNTITLED_PREFIX) {
            if let Some(c) = &self.conn {
                // Riwayat lama berkas tujuan (ditimpa) digantikan riwayat ini.
                let _ = c.execute("DELETE FROM activity_log WHERE doc_key = ?1", params![key]);
                let _ = c.execute(
                    "UPDATE activity_log SET doc_key = ?1 WHERE doc_key = ?2",
                    params![key, self.doc_key],
                );
            }
            self.doc_key = key;
        } else {
            self.set_document(key);
        }
    }

    /// Buang riwayat dokumen tanpa nama dari sesi lain (dipanggil saat start).
    pub fn purge_stale_untitled(&mut self) {
        let Some(c) = &self.conn else { return };
        let mine = format!("{UNTITLED_PREFIX}{}:%", crate::recovery::session_key());
        let _ = c.execute(
            "DELETE FROM activity_log WHERE doc_key LIKE ?1 AND doc_key NOT LIKE ?2",
            params![format!("{UNTITLED_PREFIX}%"), mine],
        );
    }

    /// Cabang aktif.
    pub fn current_branch(&self) -> &str {
        &self.branch
    }

    /// Mulai cabang baru `cabang-<n>` dari entri `id`: entri berikutnya
    /// dicatat di cabang itu dengan `parent_id = id`. Merge otomatis di luar
    /// lingkup.
    pub fn start_branch_from(&mut self, id: i64) -> String {
        let existing: i64 = self
            .conn
            .as_ref()
            .and_then(|c| {
                c.query_row(
                    "SELECT COUNT(DISTINCT branch) FROM activity_log WHERE branch != ?1 AND doc_key = ?2",
                    params![MAIN_BRANCH, self.doc_key],
                    |r| r.get(0),
                )
                .ok()
            })
            .unwrap_or(0);
        let mut n = existing + 1;
        let taken = |name: &str| -> bool {
            self.conn
                .as_ref()
                .and_then(|c| {
                    c.query_row(
                        "SELECT COUNT(*) FROM activity_log WHERE branch = ?1 AND doc_key = ?2",
                        params![name, self.doc_key],
                        |r| r.get::<_, i64>(0),
                    )
                    .ok()
                })
                .unwrap_or(0)
                > 0
        };
        while taken(&format!("cabang-{n}")) {
            n += 1;
        }
        self.branch = format!("cabang-{n}");
        self.pending_parent = Some(id);
        self.branch.clone()
    }

    /// `<data_dir>/ducad_history.db` (desktop `$HOME/.ducad`, tablet di
    /// dalam sandbox aplikasi; lihat `platform::data_dir`).
    pub(crate) fn resolve_db_path() -> PathBuf {
        crate::platform::data_dir().join("ducad_history.db")
    }

    /// Catat aktivitas baru ke SQLite bersama snapshot dokumen JSON, dan batasi
    /// riwayat dokumen ini ke [`MAX_PER_DOCUMENT`] entri terbaru.
    pub fn log_activity(
        &mut self,
        kind: ActivityKindUi,
        action: &str,
        details: &str,
        snapshot: Option<&str>,
    ) {
        let Some(conn) = &mut self.conn else { return };

        // Tanggal ikut dicatat: riwayat kini bertahan lintas hari.
        let now = Local::now();
        let timestamp = now.format("%Y-%m-%d %H:%M:%S").to_string();
        let kind_str = match kind {
            ActivityKindUi::Sketch2D => "2D",
            ActivityKindUi::Solid3D => "3D",
        };

        let parent = self.pending_parent.take();
        let res = conn.execute(
            "INSERT INTO activity_log (timestamp, kind, action, details, snapshot, parent_id, branch, doc_key) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![timestamp, kind_str, action, details, snapshot, parent, self.branch, self.doc_key],
        );

        if let Err(e) = res {
            log::warn!("Gagal mencatat riwayat aktivitas ke SQLite: {}", e);
            return;
        }

        // Pangkas riwayat dokumen ini ke `MAX_PER_DOCUMENT` entri terbaru —
        // kecuali titik cabang (entri yang dirujuk `parent_id` entri lain) dan
        // entri pembuka cabang (yang menyimpan `parent_id`): tanpa yang kedua,
        // rujukan hilang lebih dulu dan titik cabang ikut terpangkas.
        let prune_res = conn.execute(
            "DELETE FROM activity_log \
             WHERE doc_key = ?1 \
               AND id NOT IN (SELECT id FROM activity_log WHERE doc_key = ?1 ORDER BY id DESC LIMIT ?2) \
               AND parent_id IS NULL \
               AND id NOT IN (SELECT parent_id FROM activity_log WHERE parent_id IS NOT NULL)",
            params![self.doc_key, MAX_PER_DOCUMENT],
        );
        if let Err(e) = prune_res {
            log::warn!("Gagal memangkas riwayat aktivitas lama: {}", e);
        }
        // Batas keras lintas dokumen: yang tertua dibuang lebih dulu, apa pun
        // dokumennya (termasuk titik cabang berkas yang lama tidak dibuka).
        let _ = conn.execute(
            "DELETE FROM activity_log \
             WHERE id NOT IN (SELECT id FROM activity_log ORDER BY id DESC LIMIT ?1)",
            params![MAX_TOTAL],
        );
    }

    /// Ambil snapshot JSON berdasarkan `id` entri log.
    pub fn get_snapshot(&self, id: i64) -> Option<String> {
        let conn = self.conn.as_ref()?;
        let mut stmt = conn
            .prepare("SELECT snapshot FROM activity_log WHERE id = ?1")
            .ok()?;
        let snap: Option<String> = stmt.query_row(params![id], |row| row.get(0)).ok()?;
        snap
    }

    /// Muat riwayat aktivitas dokumen aktif (terbaru di atas).
    pub fn load_activities(&self) -> Vec<ActivityItemInfo> {
        let Some(conn) = &self.conn else { return Vec::new() };

        let mut stmt = match conn.prepare(
            "SELECT id, timestamp, kind, action, details, branch FROM activity_log \
             WHERE doc_key = ?1 ORDER BY id DESC LIMIT ?2",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::error!("Gagal menyiapkan query riwayat aktivitas: {}", e);
                return Vec::new();
            }
        };

        let rows = match stmt.query_map(params![self.doc_key, MAX_PER_DOCUMENT], |row| {
            let id: i64 = row.get(0)?;
            let timestamp: String = row.get(1)?;
            let kind_str: String = row.get(2)?;
            let action: String = row.get(3)?;
            let details: String = row.get(4)?;
            let branch: String = row.get(5)?;

            let kind = if kind_str == "2D" {
                ActivityKindUi::Sketch2D
            } else {
                ActivityKindUi::Solid3D
            };

            Ok(ActivityItemInfo {
                id,
                timestamp,
                kind,
                action,
                details,
                branch,
            })
        }) {
            Ok(r) => r,
            Err(e) => {
                log::error!("Gagal membaca baris riwayat aktivitas: {}", e);
                return Vec::new();
            }
        };

        rows.filter_map(Result::ok).collect()
    }

    /// Hapus riwayat aktivitas dokumen aktif (dokumen lain tidak tersentuh).
    pub fn clear(&mut self) {
        if let Some(conn) = &mut self.conn {
            let _ = conn.execute("DELETE FROM activity_log WHERE doc_key = ?1", params![self.doc_key]);
        }
        self.branch = MAIN_BRANCH.to_string();
        self.pending_parent = None;
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        let init_sql = "
            CREATE TABLE IF NOT EXISTS activity_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp TEXT NOT NULL,
                kind TEXT NOT NULL,
                action TEXT NOT NULL,
                details TEXT NOT NULL,
                snapshot TEXT
            );
        ";
        conn.execute(init_sql, []).unwrap();
        migrate(&conn);
        Self::with_conn(Some(conn), PathBuf::from(":memory:"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_db_insert_and_load() {
        let mut db = HistoryDb::in_memory();
        assert!(db.load_activities().is_empty());

        db.log_activity(ActivityKindUi::Sketch2D, "Line", "Panjang 50.0mm", Some("{\"mock\": 1}"));
        db.log_activity(ActivityKindUi::Solid3D, "Extrude", "Tinggi 20.0mm", Some("{\"mock\": 2}"));

        let items = db.load_activities();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].action, "Extrude");
        assert_eq!(items[0].kind, ActivityKindUi::Solid3D);
        assert_eq!(items[1].action, "Line");
        assert_eq!(items[1].kind, ActivityKindUi::Sketch2D);

        let snap1 = db.get_snapshot(items[0].id);
        assert_eq!(snap1.as_deref(), Some("{\"mock\": 2}"));
    }

    #[test]
    fn test_history_db_100_limit_pruning() {
        let mut db = HistoryDb::in_memory();

        for i in 1..=120 {
            db.log_activity(
                ActivityKindUi::Sketch2D,
                &format!("Aksi #{}", i),
                &format!("Detail #{}", i),
                None,
            );
        }

        let items = db.load_activities();
        assert_eq!(items.len(), 100);
        // Item paling baru harus Aksi #120
        assert_eq!(items[0].action, "Aksi #120");
        // Item paling lama di 100 list harus Aksi #21 (karena 1..=20 sudah dipangkas)
        assert_eq!(items[99].action, "Aksi #21");
    }

    #[test]
    fn branch_from_history_records_parent_and_survives_pruning() {
        let mut db = HistoryDb::in_memory();
        db.log_activity(ActivityKindUi::Solid3D, "A", "", Some("{}"));
        db.log_activity(ActivityKindUi::Solid3D, "B", "", Some("{}"));
        let a_id = db.load_activities()[1].id;
        let name = db.start_branch_from(a_id);
        assert_eq!(name, "cabang-1");
        db.log_activity(ActivityKindUi::Solid3D, "C", "", None);
        db.log_activity(ActivityKindUi::Solid3D, "D", "", None);
        let items = db.load_activities();
        assert_eq!(items[0].branch, "cabang-1");
        assert_eq!(items[2].branch, "main");
        let conn = db.conn.as_ref().unwrap();
        let parent: Option<i64> = conn
            .query_row("SELECT parent_id FROM activity_log WHERE action = 'C'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(parent, Some(a_id), "entri pertama cabang menunjuk titik cabang");
        let parent_d: Option<i64> = conn
            .query_row("SELECT parent_id FROM activity_log WHERE action = 'D'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(parent_d, None);

        // 150 entri baru: titik cabang "A" tetap ada meski di luar 100 terbaru.
        for i in 0..150 {
            db.log_activity(ActivityKindUi::Sketch2D, &format!("x{i}"), "", None);
        }
        assert!(db.get_snapshot(a_id).is_some(), "titik cabang tidak ikut dipangkas");
        assert_eq!(db.start_branch_from(a_id), "cabang-2");
    }

    #[test]
    fn migration_keeps_legacy_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE activity_log (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp TEXT NOT NULL, \
             kind TEXT NOT NULL, action TEXT NOT NULL, details TEXT NOT NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO activity_log (timestamp, kind, action, details) VALUES ('10:00:00', '3D', 'Lama', 'd')",
            [],
        )
        .unwrap();
        migrate(&conn);
        migrate(&conn);
        let mut db = HistoryDb::with_conn(Some(conn), PathBuf::from(":memory:"));
        // Baris lama tanpa kunci dokumen tidak tampil di dokumen mana pun…
        assert!(db.load_activities().is_empty());
        // …tetapi kolom barunya terbaca.
        db.set_document(String::new());
        let items = db.load_activities();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].action, "Lama");
        assert_eq!(items[0].branch, "main");
    }

    /// Riwayat per dokumen: berkas lain tidak tercampur, riwayat dokumen
    /// tanpa nama pindah ke berkas saat disimpan, dan bertahan setelah
    /// "aplikasi dibuka lagi" (koneksi yang sama dibuka ulang).
    #[test]
    fn history_is_per_document_and_follows_save() {
        let dir = std::env::temp_dir().join(format!("ducad-hist-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let db_path = dir.join("h.db");
        let _ = std::fs::remove_file(&db_path);
        let open = || {
            let c = Connection::open(&db_path).unwrap();
            c.execute(
                "CREATE TABLE IF NOT EXISTS activity_log (id INTEGER PRIMARY KEY AUTOINCREMENT, \
                 timestamp TEXT NOT NULL, kind TEXT NOT NULL, action TEXT NOT NULL, \
                 details TEXT NOT NULL, snapshot TEXT)",
                [],
            )
            .unwrap();
            migrate(&c);
            HistoryDb::with_conn(Some(c), db_path.clone())
        };

        let mut db = open();
        db.log_activity(ActivityKindUi::Solid3D, "Draf", "", Some("{}"));
        db.adopt_document("file:/tmp/a.ducad".into());
        assert_eq!(db.load_activities().len(), 1, "riwayat draf ikut ke berkas");
        db.log_activity(ActivityKindUi::Solid3D, "A2", "", None);

        db.set_document("file:/tmp/b.ducad".into());
        assert!(db.load_activities().is_empty(), "berkas lain tidak tercampur");
        db.log_activity(ActivityKindUi::Solid3D, "B1", "", None);
        let b_first = db.load_activities()[0].id;
        db.start_branch_from(b_first);
        db.log_activity(ActivityKindUi::Solid3D, "B2", "", None);
        db.clear();
        assert!(db.load_activities().is_empty());
        drop(db);

        // "Buka aplikasi lagi" lalu buka berkas a.
        let mut db = open();
        db.purge_stale_untitled();
        db.set_document("file:/tmp/a.ducad".into());
        let names: Vec<String> = db.load_activities().into_iter().map(|i| i.action).collect();
        assert_eq!(names, ["A2", "Draf"], "riwayat berkas bertahan setelah restart");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_untitled_history_is_purged_but_current_session_kept() {
        let mut db = HistoryDb::in_memory();
        db.set_document("untitled:sesi-lama:1".into());
        db.log_activity(ActivityKindUi::Solid3D, "Lama", "", None);
        db.new_untitled();
        db.log_activity(ActivityKindUi::Solid3D, "Kini", "", None);
        db.purge_stale_untitled();
        assert_eq!(db.load_activities().len(), 1);
        db.set_document("untitled:sesi-lama:1".into());
        assert!(db.load_activities().is_empty());
    }

    #[test]
    fn branch_resumes_after_reopening_document() {
        let mut db = HistoryDb::in_memory();
        db.set_document("file:/x.ducad".into());
        db.log_activity(ActivityKindUi::Solid3D, "A", "", Some("{}"));
        let a = db.load_activities()[0].id;
        db.start_branch_from(a);
        db.log_activity(ActivityKindUi::Solid3D, "B", "", None);
        db.set_document("file:/y.ducad".into());
        assert_eq!(db.current_branch(), MAIN_BRANCH);
        db.set_document("file:/x.ducad".into());
        assert_eq!(db.current_branch(), "cabang-1");
    }

    #[test]
    fn test_history_db_clear() {
        let mut db = HistoryDb::in_memory();
        db.log_activity(ActivityKindUi::Sketch2D, "Circle", "Radius 15.0mm", None);
        assert_eq!(db.load_activities().len(), 1);

        db.clear();
        assert_eq!(db.load_activities().len(), 0);
    }
}

#[cfg(test)]
mod app_branch_tests {
    use crate::app::DuCADApp;
    use ducad_ui::ActivityKindUi;

    #[test]
    fn branch_from_history_restores_and_switches_branch() {
        let mut app = DuCADApp::new_for_test();
        let geo = ducad_engine::compute::primitive(
            &ducad_engine::compute::PrimitiveShape::Box { size: [10.0, 10.0, 10.0], centered: false },
            [0.0; 3],
        )
        .unwrap();
        let id = app.model.doc.add_body("A");
        app.model.geometry.insert(id, geo);
        app.record_activity(ActivityKindUi::Solid3D, "Satu body", "");
        let first = app.activity_cache[0].id;
        let geo2 = ducad_engine::compute::primitive(
            &ducad_engine::compute::PrimitiveShape::Sphere { r: 2.0 },
            [30.0, 0.0, 0.0],
        )
        .unwrap();
        let id2 = app.model.doc.add_body("B");
        app.model.geometry.insert(id2, geo2);
        app.record_activity(ActivityKindUi::Solid3D, "Dua body", "");
        assert_eq!(app.model.doc.bodies.len(), 2);

        app.branch_from_history(first);
        assert_eq!(app.model.doc.bodies.len(), 1, "snapshot entri pertama dipulihkan");
        assert_eq!(app.history_db.current_branch(), "cabang-1");
        assert_eq!(app.activity_cache[0].branch, "cabang-1");
        assert_eq!(app.activity_cache[1].branch, "main");
    }

    /// Time-Travel: snapshot memuat `design`, jadi melompat kembali ke entri
    /// riwayat memulihkan oplog (Feature Tree) dan tidak dianggap basi.
    #[test]
    fn jump_to_history_restores_oplog_not_stale() {
        use serde_json::json;
        let mut app = DuCADApp::new_for_test();
        let out = app
            .agent_call_local(
                "run_ops",
                json!({ "ops": [{ "op": "primitive", "id": "kotak",
                                  "shape": { "box": { "size": [20, 20, 20] } } }] }),
            )
            .unwrap();
        assert!(!out.is_error, "{}", out.payload);
        assert_eq!(app.agent_meta.design.oplog.len(), 1);
        app.record_activity(ActivityKindUi::Solid3D, "Kotak", "");
        let first = app.activity_cache[0].id;
        let snap = app.history_db.get_snapshot(first).expect("snapshot ada");
        assert!(snap.contains("\"oplog\""), "snapshot harus memuat design: {snap}");

        let out = app
            .agent_call_local(
                "run_ops",
                json!({ "ops": [{"op":"fillet","id":"f1","body":"kotak","edges":"|Z","radius":2}] }),
            )
            .unwrap();
        assert!(!out.is_error, "{}", out.payload);
        assert_eq!(app.agent_meta.design.oplog.len(), 2);

        app.restore_snapshot_from_json(&snap).unwrap();
        let ids: Vec<&str> = app.agent_meta.design.oplog.iter().map(|o| o.id()).collect();
        assert_eq!(ids, ["kotak"], "oplog snapshot dipulihkan");
        app.sync_agent_meta();
        assert!(
            !app.agent_meta.warnings.iter().any(|w| w == "oplog_stale"),
            "oplog tidak boleh dibuang setelah Time-Travel"
        );
        assert_eq!(app.agent_meta.design.oplog.len(), 1);
    }
}
