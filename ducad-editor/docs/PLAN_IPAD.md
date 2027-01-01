# Rencana Peningkatan DUCAD di iPad dan iPhone

**Status:** sedang dikerjakan; lihat tabel Kemajuan.
**Dasar audit:** pembacaan statis kode pada commit `372b85c0` (v0.11.2), 2027-01-01.
**Pembaca:** pelaksana (manusia atau model) yang belum pernah melihat percakapan
audit. Dokumen ini berdiri sendiri.

**Yang belum pernah terjadi:** tidak ada satu pun butir di sini yang diuji di
iPad nyata, di simulator, atau dengan Xcode. Mesin audit hanya punya
CommandLineTools, tanpa Xcode, tanpa sertifikat, tanpa `.env`. Setiap temuan
diberi label bukti:

- **[kode]** terbaca langsung di sumber; perilakunya pasti dari kodenya.
- **[egui]** bergantung pada perilaku internal egui/egui-winit/winit. Lockfile
  mengunci egui 0.38.1; audit membaca sumber 0.36.2. Periksa ulang di versi
  terkunci sebelum mengubah kode.
- **[perangkat]** hanya bisa dipastikan di iPad. Jangan "memperbaiki" sebelum
  gejalanya direproduksi.

Rujukan `berkas:baris` relatif terhadap `ducad-editor/` dan akan bergeser;
cari nama fungsi bila barisnya tidak cocok.

---

## Kemajuan

| Paket | Status kode | Yang masih terbuka |
|---|---|---|
| WP0 | A, B2–B6 selesai | B1: satu build sungguhan ke TestFlight (butuh Xcode dan kredensial). Lane CI iOS: terapkan `docs/ci/ios-lane.patch` dengan akun yang punya scope `workflow` (`git apply ducad-editor/docs/ci/ios-lane.patch` dari root repo) |
| WP1 | selesai | Uji perangkat B6.9–B6.12, B6.18–B6.21. Ditunda: picker foto (`PHPickerViewController`), penyuntingan di tempat (1.4 tahap 2). "Simpan ke Files" memakai tombol bawaan share sheet |
| WP2 | selesai | Uji perangkat B6.1, B6.3, B6.5, B6.13, B6.22–B6.24. 2.3 dikerjakan berbeda: winit iOS sudah melaporkan `force` untuk setiap sentuhan Pencil (termasuk 0), jadi `force.is_some()` cukup dan pengamat `UIGestureRecognizer` tidak diperlukan. Gerbangnya `input/touch_router.rs`, dijalankan di `raw_input_hook` |
| WP4 | selesai | Uji perangkat B6.2, B6.4, B6.8, B6.25–B6.28. Keyboard sistem mengecilkan area isi sehingga semua panel bergeser bersama. Skala antarmuka dan mode sentuh disimpan per perangkat, tidak disinkronkan. Ukuran minimum jendela 360 × 500 (bukan 768 × 600) supaya Slide Over tetap bisa; tata letak sempitnya dikerjakan di WP8 |
| WP3 | selesai | Uji perangkat B6.29–B6.31. Dikerjakan sebagai satu strip tombol kontekstual (`touch_keys_ui.rs`), bukan tombol di tiap HUD. Temuan baru: winit iOS tidak meneruskan pintasan keyboard fisik, jadi petunjuk pintasan disembunyikan di tablet sampai `UIKeyCommand` ada (WP6) |
| WP5 | selesai, kecuali angka perangkat | Angka CPU ada di `docs/PERF_BASELINE.md`: frame diam 1,39 → 0,29 ms pada 144 body. Cache 5.1 tidak dikerjakan karena terukur tidak berguna. Masih terbuka: angka di iPad (B6.32), uji latar belakang (B6.33), dan F4 (present mode dan power preference, menunggu angka perangkat) |
| WP6 | selesai | Uji perangkat B6.35–B6.37. Pintasan didaftarkan ke view controller winit (`key_commands.rs`); belum dipastikan UIKit memanggilnya saat tidak ada kotak teks yang fokus, karena view winit melepas first responder. Bila tidak, panggil `becomeFirstResponder` pada controller |
| WP8 | selesai, kecuali uji perangkat dan dua keputusan produk | Uji perangkat B8. Menunggu pemilik produk: (a) fitur yang disembunyikan di iPhone (8.6; sekarang semuanya tetap ada), (b) menyalakan iPhone untuk rilis publik (lihat "Menyalakan iPhone" di 8.1). Perbedaan dari rencana ada di "Catatan pelaksanaan WP8" |

Type-check iOS dijalankan dengan `cargo clippy --target aarch64-apple-ios -p
ducad-app -- -D warnings`. Penautan, signing, dan perilaku di perangkat belum
pernah diuji.

---

## 1. Ringkasan

DUCAD di iPad sudah punya fondasi yang benar: satu basis kode Rust, siklus hidup
UIScene, picker Files, share sheet, Pencil (tekanan, ketuk ganda, hover), keypad
ringkas, autosave, dan peringatan memori. Yang kurang ada di empat tempat:

1. **Pekerjaan pengguna bisa hilang atau tertimpa.** "Simpan Sebagai" selalu
   menulis `Documents/model.ducad`; dokumen kedua menimpa yang pertama.
2. **Gestur sentuh tidak bersih.** Cubit diterapkan dua kali, jari pertama tetap
   bertindak sebagai mouse saat gestur dua jari, dan deteksi Pencil menebak dari
   tekanan.
3. **Sebagian fitur hanya bisa dicapai dengan keyboard fisik.**
4. **Jalur rilis lama tidak akan lolos App Store Connect.** Sudah diganti
   (WP0 A), tetapi belum pernah dijalankan terhadap Xcode sungguhan.

Urutan kerja: WP0 → WP1 → WP2 → WP4 → WP3 → WP5 → WP6 → WP8. WP7 (uji perangkat)
berjalan di akhir setiap paket, bukan di akhir proyek.

Tata letak iPhone (WP8) sudah ada di kode, tetapi build App Store masih khusus
iPad dan belum ada yang diuji di iPhone sungguhan. WP8 mengerjakannya sebagai UI
responsif yang ditentukan ukuran area isi, sehingga iPad di Slide Over dan
Split View ikut mendapat manfaatnya.

---

## 2. Aturan kerja untuk pelaksana

1. **Baca dulu:** `docs/TABLET.md`, `docs/adr/0009-jangan-crash.md`,
   `crates/ducad-app/src/{platform.rs,mobile.rs,apple_ios.rs}`.
2. **Keputusan platform hanya di `platform.rs`.** Jangan menebar
   `cfg(target_os = "ios")` di modul UI. Kode UIKit hanya di `apple_ios.rs`,
   dipanggil lewat fungsi tipis di `platform.rs` yang punya cabang desktop.
3. **Logika harus teruji di macOS.** Pisahkan keputusan (fungsi murni, teruji)
   dari efek UIKit (tipis, tidak teruji). Harness yang ada:
   - `DuCADApp::new_for_test()` membangun aplikasi tanpa jendela.
   - `Rig` di `crates/ducad-app/src/ui_lock.rs` (sekitar baris 250–290)
     menyuapkan event egui sintetis per frame.
   - Contoh tes sentuh: `mobile.rs` (`finger_navigation_only_for_finger_in_pencil_only_mode`),
     `ink/mod.rs` (`touch_sequence_produces_one_stroke_one_undo`).
4. **Teks UI lewat `ducad_i18n::t!`**, tambahkan kunci di semua bahasa yang ada.
   Komentar kode dan dokumen dalam bahasa Indonesia, mengikuti repo.
5. **`unsafe` objc2** wajib diberi komentar `// SAFETY:` seperti yang sudah ada.
   Objek ObjC yang harus hidup disimpan di `thread_local` thread utama.
6. **Gerbang tiap PR:**
   ```bash
   cd ducad-editor
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test -p ducad-app -p ducad-ui
   ./build_ipad.sh check          # type-check aarch64-apple-ios; butuh Xcode
   ```
   Jangan jalankan `cargo fmt --all`: basis kode sengaja belum diformat
   (lihat komentar job `fmt` di `.github/workflows/ci.yml`).
   `./build_ipad.sh check` wajib: banyak kode iOS tidak ikut terkompilasi di macOS.
7. **Satu paket kerja = satu PR** atau lebih kecil. Jangan gabungkan perbaikan
   gestur dengan perubahan tata letak.
8. **Jangan commit `.env`**, berkas `.p8`, atau berkas `._*`.
9. Setelah tiap paket, perbarui `docs/TABLET.md` dan ceklis B6 di
   `docs/CEKLIS_UJI_GUI.md`.

---

## 3. Temuan audit

Prioritas: **P0** kehilangan data atau rilis gagal; **P1** alur utama rusak atau
sangat mengganggu; **P2** kualitas.

### 3.1 Rilis dan build

| # | P | Temuan | Bukti |
|---|---|---|---|
| R1 | P0 | `publish` lama merakit `.app` dengan tangan: tanpa `Assets.car`, tanpa LaunchScreen terkompilasi, tanpa kunci `DT*` dari Xcode. App Store Connect menolak bundle seperti itu. | **[kode]** `build_ipad.sh` sebelum commit ini. Sudah diganti. |
| R2 | P0 | Gagal signing jatuh diam-diam ke ad-hoc (`2>/dev/null \|\| true`); gagal `altool --validate-app` diabaikan lalu tetap unggah. | **[kode]** sama. Sudah diganti. |
| R3 | P0 | Build number = digit versi digabung. Tidak bisa mengunggah ulang versi yang sama, dan tidak monoton: `0.11.10 → 1110`, `0.12.0 → 120`. | **[kode]** `build_macos.sh:59-61`, `scripts/release-tag.sh:110`, `apple/scripts/generate_project.py:41`. iPad sudah diganti; macOS belum (WP0 B). |
| R4 | P1 | `.cargo/config.toml` menautkan `libclang_rt.ios.a` dengan jalur absolut yang memuat versi clang (`.../clang/21/...`). Xcode lain berarti gagal link. | **[kode]** `.cargo/config.toml:1-4` |
| R5 | P1 | `generate_project.py` menulis `TARGETED_DEVICE_FAMILY = "1,2"`, sedangkan pbxproj yang di-commit `2`. `make xcode-archive-ios` bergantung pada `xcode-project`, jadi menjalankannya diam-diam mengubah aplikasi menjadi iPhone+iPad. | **[kode]** `generate_project.py:409,435`, `Makefile:390-395`, `DUCAD.xcodeproj/project.pbxproj:317` |
| R6 | P1 | Tidak ada `PrivacyInfo.xcprivacy`. Rust std memakai API "required reason" (stempel waktu berkas, jam sistem). | **[kode]** tidak ada di `apple/`. Apple mengirim peringatan ITMS-91053 dan bisa menolak. |
| R7 | P1 | Dua Info.plist iOS yang berbeda isi: `apple/ios/Info.plist` (dipakai Xcode) dan `crates/ducad-app/ios/Info.plist.template` (dipakai bundle simulator). Orientasinya tidak sama. | **[kode]** kedua berkas |
| R8 | P2 | `publish_apple_all.sh` menolak jalan tanpa `APPLE_ID`/`APPLE_PASSWORD`, padahal iPad kini bisa memakai kunci API. | **[kode]** `publish_apple_all.sh:110-114` |
| R9 | P2 | Repo berada di volume non-APFS; macOS menabur `._*` (termasuk di `.git/objects/pack`, yang membuat git mengeluh "non-monotonic index"). | **[kode]** `git status`, `stat -f %T .` |
| R10 | P2 | Tidak ada lane CI yang mengompilasi target iOS. | **[kode]** `.github/workflows/ci.yml` |

### 3.2 Berkas dan data

| # | P | Temuan | Bukti |
|---|---|---|---|
| D1 | P0 | "Simpan Sebagai" di iPad selalu `Documents/model.ducad`, tanpa tanya nama, tanpa cek tabrakan. Ekspor bernama tetap juga saling menimpa (`model.step`, `model.stl`, `render.png`). | **[kode]** `file_io.rs:48-60` (`pick_save_path` iOS), `:126-131` (`save_native_as`) |
| D2 | P0 | Sesi akun, cache avatar, pengaturan chat, dan kunci API ditulis ke `$HOME/.ducad`, bukan `platform::data_dir()`. Di iOS `HOME` adalah akar kontainer. Galat simpan sesi dibuang (`let _ = save_account`). | **[kode]** `ducad-cloud/src/auth.rs:499-504`, `ducad-cloud/src/avatar.rs:49`, `ducad-chat/src/config.rs:236-242`, `ducad-assist/src/gguf.rs:21`, `ducad-engine/src/firm.rs:213`, `app.rs:2051,2065`. **[perangkat]** apakah tulisannya benar-benar gagal. |
| D3 | P1 | Tiga tombol memanggil `pick_open_path`, yang di iOS mengembalikan berkas terbaru di Documents, bukan membuka picker: unggah avatar, lampiran gambar chat, sisip SVG. | **[kode]** `app.rs:3111`, `chat_ui.rs:511`, `svg_insert.rs:104`, `file_io.rs:21-24` |
| D4 | P1 | Berkas dibuka sebagai salinan (`asCopy: true`), lalu jalur salinan itu menjadi `current_file_path`. "Simpan" memperbarui salinan, bukan berkas asli di Files/iCloud. | **[kode]** `apple_ios.rs:293-297`, `file_io.rs` (`open_native_path`) |
| D5 | P1 | Tidak ada "Buka di DUCAD": `CFBundleDocumentTypes` dan deklarasi UTType `.ducad` tidak ada, `scene:openURLContexts:` tidak diimplementasikan. `LSSupportsOpeningDocumentsInPlace` diset tanpa tipe dokumen. | **[kode]** `apple/ios/Info.plist`, `apple_ios.rs:183-220` |
| D6 | P2 | Ekspor motion ditulis ke Application Support (tak terlihat di Files) tanpa share sheet. | **[kode]** `motion_tools.rs:401` |
| D7 | P2 | "Dokumen baru" tidak memeriksa perubahan yang belum disimpan. | **[kode]** `app.rs:2302,2322`, `document.rs:689`; perlu dikonfirmasi |

### 3.3 Input sentuh dan Pencil

| # | P | Temuan | Bukti |
|---|---|---|---|
| T1 | P1 | Cubit diterapkan dua kali per frame: `zoom_at(zoom_delta())` lalu `zoom_at(touch.zoom_delta)`. Lembar gambar sudah benar (menjaga dengan `multi_touch().is_none()`). | **[kode]** `input/navigation.rs:46-49` dan `:74`; pembanding `ducad-ui/src/drawing_sheet_view.rs:1364`. **[egui]** `zoom_delta()` memuat nilai multi-sentuh. |
| T2 | P1 | Saat gestur dua jari, jari pertama tetap menjadi pointer primer. Orbit satu jari menumpuk dengan orbit/pan dua jari; pada tool gambar, cubit ikut membuat geometri; coretan tinta jari pertama tetap berlanjut dan ter-commit. | **[kode]** `input/navigation.rs:23-37` vs `:56-75`, `input/sketch.rs:424` (`handle_drag_create`), `ink/input.rs:86-89`. **[egui]** emulasi pointer. |
| T3 | P1 | Pencil dikenali dari `force > 0`. `Start` Pencil bertekanan nol dibuang di mode Hanya Pencil, dan `Move` berikutnya gagal cek `active_touch_id`, sehingga seluruh coretan hilang. | **[kode]** `ink/input.rs:77-83`, `mobile.rs:84-91` |
| T4 | P1 | Penolakan telapak hanya ada di mode Hanya Pencil, dan tidak menyeluruh. Medan `palm_rejection` dan `pressure_enabled` dideklarasikan tetapi tidak dibaca. Bawaan `PencilAndFinger`: telapak bisa menggambar. | **[kode]** `ducad-ui/src/touch.rs:95-106`; jalur tanpa penjaga: `input/sketch.rs:2400-2422, 2528, 2839, 2309` |
| T5 | P2 | Tekan-lama tidak konsisten. `context_menu` egui terbuka dengan tekan-lama, tetapi penangan `secondary_clicked()` polos tidak punya pemicu sentuh. | **[kode]** `ducad-ui/src/chat_panel.rs:1117`, `ducad-ui/src/drawing_sheet_view.rs:1380`, `overlay/dimensions.rs:367,693` |
| T6 | P2 | Nama tool hanya ada di tooltip hover; tombol rail hanya ikon. | **[kode]** `ducad-ui/src/left_toolbar.rs:596`, `ducad-ui/src/top_bar.rs:1217` |

### 3.4 Fitur yang butuh keyboard fisik

Sudah ada padanan layar: undo/redo, hapus, palet perintah, selesai/batal
Spline dan Line, konfirmasi HUD.

| # | P | Celah | Bukti [kode] |
|---|---|---|---|
| K1 | P1 | Pen: menyelesaikan jalur terbuka dan menghapus node terakhir butuh Enter/Esc/Backspace. | `vector/input.rs:592-596`; `pen_finish` (`:96`), `pen_undo_node` (`:104`) |
| K2 | P1 | NodeEdit: hapus node butuh Delete. | `vector/input.rs:599-601`; `node_edit_delete_selected` (`:293`) |
| K3 | P1 | Freehand: terima/tolak butuh Enter/Esc. | `input/sketch.rs:2423-2426`; `freehand_accept` (`freehand.rs:213`) |
| K4 | P1 | Pilih-banyak di 3D dan di laci Items butuh Shift/Cmd. | `input/sketch.rs:1620-1627`, `ducad-ui/src/items_drawer.rs:798,820,843,961` |
| K5 | P2 | Geser 1 mm butuh tombol panah. | `input/sketch.rs:1329-1366` |
| K6 | P2 | Rotasi sudut bebas dan kekangan Pen butuh Shift/Alt. | `overlay/dimensions.rs:3799,3840,3881`, `vector/input.rs:558` |
| K7 | P2 | Polygon/Slot setengah jadi tidak punya tombol batal di HUD. | `overlay/dimensions.rs:2359-2400` |

### 3.5 Tata letak

| # | P | Temuan | Bukti |
|---|---|---|---|
| L1 | P1 | Hanya safe area atas yang ditangani. Pil zoom berjarak 16 pt dari tepi bawah, di zona indikator home. | **[kode]** `apple_ios.rs:66-76`, `app.rs:2174,4056,4149-4151,4948,4998` |
| L2 | P1 | Target sentuh 44 pt tidak diterapkan saat start. Startup memanggil `apply_theme` (28 pt); `apply_with_touch` baru jalan saat mode sentuh diganti; ganti tema mengembalikannya ke 28. Mode sentuh tidak disimpan. | **[kode]** `app.rs:588`, `ducad-ui/src/theme.rs:15,271`, `app.rs:2346,2408,2414`, `input/shortcuts.rs:548,581`, `ui/menus.rs:162`, `cloud_ui.rs:34-38` |
| L3 | P1 | Chrome utama di bawah 44 pt di semua mode: rail maksimal 32 pt, header dan context bar dikunci 28 pt. | **[kode]** `ducad-ui/src/left_toolbar.rs:498`, `top_bar.rs:216,240`, `context_bar.rs:120`, `sketch_hud.rs:43` |
| L4 | P1 | `UIRequiresFullScreen = true`. Kunci ini usang sejak iPadOS 26 dan akan diabaikan; aplikasi akan dipaksa bisa diubah ukurannya. Daftar orientasi iPad juga ganjil (`LandscapeLeft`, `LandscapeRight`, `PortraitUpsideDown`, tanpa `Portrait`). | **[kode]** `apple/ios/Info.plist` |
| L5 | P2 | Bila pengguna memilih keyboard sistem, tidak ada kode yang menggeser kolom yang tertutup. | **[kode]** `ducad-ui/src/compact_keyboard.rs:295,408` |
| L6 | P2 | Hanya header yang punya breakpoint (920 dan 780 pt). Sidebar chat minimal 280 pt. Tidak ada skala UI selain ukuran ikon. | **[kode]** `top_bar.rs:225-226`, `chat_panel.rs:1238` |

### 3.6 Performa dan baterai

| # | P | Temuan | Bukti |
|---|---|---|---|
| F1 | P1 | Garis overlay, tepi bodi, mesh gabungan, dan instance dibangun ulang di CPU setiap repaint. Unggahan GPU di-cache lewat sidik jari, tetapi vektornya tetap dibuat dan di-hash. | **[kode]** `app.rs:1825-1830`, `ducad-render/src/scene.rs:920-931,1089`, `overlay/lines.rs:1524-1534` |
| F2 | P2 | Repaint tanpa jeda selama menunggu OAuth dan impor. | **[kode]** `app.rs:2044-2046,2059-2060` |
| F3 | P2 | Mode foto (path tracer) repaint terus sampai selesai, tanpa cek suhu atau mode hemat daya. | **[kode]** `photo_mode.rs:32-40,482` |
| F4 | P2 | Konfigurasi GPU serba bawaan: tanpa present mode, power preference, atau batas eksplisit. | **[kode]** `lib.rs:111-120` |
| F5 | P2 | `union_all` memakai seluruh `available_parallelism()`. | **[kode]** `ducad-kernel/src/backend/truck/csg.rs:314` |
| F6 | P1 | Belum dipastikan apakah kerja GPU berhenti saat aplikasi ke latar. iOS mematikan aplikasi yang mengirim perintah Metal dari latar. | **[perangkat]** |

### 3.7 Fitur desktop yang masih tampil

| # | P | Temuan | Bukti [kode] |
|---|---|---|---|
| X1 | P2 | Agent Bridge terdaftar di palet perintah; di iOS selalu gagal. | `input/shortcuts.rs:22-24`, `agent_bridge.rs:280` |
| X2 | P2 | "Buka di slicer" memindai jalur Linux lalu melapor tidak ada. | `types.rs:354`, `slicers.rs:55-62` |
| X3 | P2 | Petunjuk pintasan (⌘O, ⌘K) tampil bagi pengguna sentuh. | `ducad-ui/src/top_bar.rs:298,392` |

Yang sudah benar dan tidak perlu disentuh: updater mati di mobile
(`update_ui.rs:82`), tautan luar lewat `UIApplication.openURL`, `rfd` tidak
terjangkau di iOS, Liquid Glass GPU mati bawaan.

---

## 4. Paket kerja

### WP0 — Jalur rilis

#### A. Sudah dikerjakan: `build_ipad.sh` baru

`./build_ipad.sh` (aksi bawaan `publish`) kini:

1. Memuat `.env` dari root repo.
2. Menghitung build number = `max(apple/ios/BUILD_NUMBER, CURRENT_PROJECT_VERSION di pbxproj) + 1`
   dan menuliskannya **sebelum** membangun, sehingga nomor tidak pernah dipakai ulang.
3. `xcodebuild archive` skema `DUCAD-iOS`, dengan `MARKETING_VERSION` dan
   `CURRENT_PROJECT_VERSION` diberikan di baris perintah (pbxproj tidak diubah).
4. Memeriksa arsip: versi, build, bundle id, arm64, `Assets.car`, tanda tangan
   tim. Gagal di sini menghentikan proses.
5. `xcodebuild -exportArchive` (`method = app-store-connect`).
6. `altool --validate-app` lalu `--upload-app`. Gagal validasi menghentikan unggah.

Arsip dan ekspor dikerjakan di `~/Library/Caches/ducad/ipad-build` (R9). IPA
disalin ke `dist/ios/DuCAD-<versi>-<build>.ipa`.

Opsi: `--bump patch|minor|major`, `--build-number N`, `--no-upload`,
`--skip-validate`, `--dry-run`, aksi `doctor` dan `version`. Aksi `sim`,
`run-sim`, `device`, `check`, `clean`, `install-deps` dipertahankan.

**Yang sudah diuji:** alur kontrol, penulisan versi, dan penanganan galat,
dengan `xcodebuild`/`xcrun`/`codesign` tiruan (mode kunci API dan Apple ID;
gagal arsip; tim salah; gagal validasi).
**Yang belum diuji:** semua yang menyentuh Xcode, signing, dan Apple.

#### B. Langkah pelaksana

**B1. Uji pertama di Mac ber-Xcode** (butuh manusia dengan akses akun Apple):

```bash
cp .env.example .env            # isi APPLE_TEAM_ID, APPLE_BUNDLE_ID, kredensial
./build_ipad.sh doctor          # harus "siap membangun dan mengunggah"
./build_ipad.sh ipa             # arsip + ekspor, tanpa unggah
./build_ipad.sh publish
```

Titik gagal yang diperkirakan, dan tindakannya:

| Gejala | Tindakan |
|---|---|
| `libclang_rt.ios.a tidak ada` | Kerjakan B2. |
| Arsip gagal "requires a development team" / "No profiles" | Tanpa kunci API, akun harus sudah masuk di Xcode > Settings > Accounts. Dengan kunci API, peran kunci minimal App Manager. |
| Arsip sukses, `CFBundleVersion arsip '112' != '113'` | Override baris perintah tidak sampai ke Info.plist. Pastikan `apple/ios/Info.plist` masih memakai `$(CURRENT_PROJECT_VERSION)`. |
| `Assets.car tidak ada` | `make xcode-assets`, dan pastikan fase Resources target iOS memuat `Assets.xcassets`. |
| `altool` tidak ada atau menolak `--upload-app` | Ganti `do_upload`: tulis ExportOptions dengan `destination = upload` dan jalankan `xcodebuild -exportArchive` dengan `-authenticationKey*`. Jalur itu hanya mendukung kunci API. |
| Validasi menolak orientasi / multitasking (ITMS-90474) | Kerjakan WP4.4. |
| Peringatan ITMS-91053 | Kerjakan B4. |

Catat hasil nyata di `docs/PACKAGING.md`. Jangan menyatakan jalur ini "bekerja"
sebelum satu build tampil di TestFlight.

**B2. Hapus jalur clang absolut (R4).** Ganti isi `[target.aarch64-apple-ios]`
di `.cargo/config.toml` dengan penemuan saat build. Pilihan yang disarankan:
`crates/ducad-app/build.rs` menjalankan `xcrun --sdk iphoneos clang --print-resource-dir`
ketika `CARGO_CFG_TARGET_OS == "ios"`, lalu mencetak
`cargo:rustc-link-arg=<resource-dir>/lib/darwin/libclang_rt.ios.a`. Sebelum itu,
cari tahu simbol apa yang memaksa tautan ini (hapus barisnya, baca galat linker)
dan tulis alasannya di komentar; bila tautan tidak lagi dibutuhkan, hapus saja.
Terima: `./build_ipad.sh check` dan `ipa` lulus di dua versi Xcode, atau di
satu versi dengan jalur lama sengaja dirusak.

**B3. Satukan sumber kebenaran proyek Xcode (R5, R7).**
- Samakan `generate_project.py` dengan pbxproj yang di-commit
  (`TARGETED_DEVICE_FAMILY = 2`). Tambahkan tes yang menjalankan generator ke
  folder sementara dan membandingkan hasilnya dengan pbxproj ter-commit, dengan
  mengabaikan baris versi.
- Lepaskan ketergantungan `xcode-archive-*`/`xcode-publish-*` pada `xcode-project`
  di `Makefile`, atau hapus target itu dan arahkan ke `build_ipad.sh`.
- Hapus `apple/scripts/publish_xcode.sh` bagian iOS setelah B1 lulus; satu jalur saja.
- Buat bundle simulator memakai `apple/ios/Info.plist` (substitusi `$(...)`
  lewat `plutil`), lalu hapus `Info.plist.template`. Perbarui
  `crates/ducad-app/tests/ios_scene_manifest.rs`.

**B4. Privacy manifest (R6).** Tambah `apple/ios/PrivacyInfo.xcprivacy`, masukkan
ke fase Resources target iOS di `generate_project.py` dan pbxproj:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>NSPrivacyTracking</key><false/>
    <key>NSPrivacyTrackingDomains</key><array/>
    <key>NSPrivacyCollectedDataTypes</key><array/>
    <key>NSPrivacyAccessedAPITypes</key>
    <array>
        <dict>
            <key>NSPrivacyAccessedAPIType</key>
            <string>NSPrivacyAccessedAPICategoryFileTimestamp</string>
            <key>NSPrivacyAccessedAPITypeReasons</key>
            <array><string>C617.1</string></array>
        </dict>
        <dict>
            <key>NSPrivacyAccessedAPIType</key>
            <string>NSPrivacyAccessedAPICategorySystemBootTime</string>
            <key>NSPrivacyAccessedAPITypeReasons</key>
            <array><string>35F9.1</string></array>
        </dict>
    </array>
</dict>
</plist>
```

Daftar kategori di atas adalah titik awal, bukan hasil pemeriksaan. Pastikan
dengan `nm -u` pada binary rilis terhadap daftar API Apple, dan isi
`NSPrivacyCollectedDataTypes` sesuai yang dikirim `ducad-cloud` (akun, email).
Tambahkan pemeriksaan `PrivacyInfo.xcprivacy` ke `verify_archive`.

**B5. Build number monoton untuk macOS (R3).** `release-tag.sh` dan
`build_macos.sh` masih menurunkan build dari digit versi. Pindahkan ke pencacah
`apple/macos/BUILD_NUMBER` dengan aturan yang sama, atau pakai
`MAJOR*10000 + MINOR*100 + PATCH`. Ini di luar iPad tetapi berbagi pbxproj;
kerjakan dalam PR terpisah.

**B6. Kecil.** Longgarkan gerbang kredensial `publish_apple_all.sh` (R8). Tambah
lane CI macOS: `rustup target add aarch64-apple-ios && cargo check --target aarch64-apple-ios -p ducad-app`
(R10). Tulis di `CONTRIBUTING.md`: simpan repo di volume APFS, atau jalankan
`dot_clean -m .` bila git mengeluh (R9).

---

### WP1 — Integritas berkas (P0)

**1.1 Nama berkas dan anti-timpa (D1).**
- Fungsi murni baru di `file_io.rs`:
  `unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf` → `nama.ext`,
  `nama 2.ext`, `nama 3.ext`. Sanitasi `stem`: buang `/`, `:`, karakter kontrol,
  titik di awal; kosong menjadi nama bawaan terjemahan.
- Dialog modal egui "Simpan sebagai" khusus mobile: kolom nama (terisi nama
  dokumen atau "Tanpa Judul"), tombol Simpan/Batal. `save_native_as` di mobile
  membuka dialog ini; penulisan terjadi saat dikonfirmasi. Simpan state dialog
  di `MobileState`.
- `pick_save_path` mobile untuk ekspor: nama = `<stem dokumen>.<ext>` lewat
  `unique_path`, bukan `default_name` tetap.
- Tambahkan "Simpan ke Files…" dengan
  `UIDocumentPickerViewController::initForExportingURLs:asCopy:` (`apple_ios.rs`,
  fungsi `present_export_picker(path)`), dipanggil setelah berkas tertulis.
- Tes: `unique_path` (tabrakan, sanitasi, unicode); dua kali "simpan sebagai"
  lewat `new_for_test()` dengan `DUCAD_DOCUMENTS_DIR` sementara menghasilkan dua
  berkas.

**1.2 Satu folder data (D2).**
- Pertama, di perangkat: log hasil `create_dir_all($HOME/.ducad)` untuk memastikan
  gejalanya.
- Tambah `data_dir()` di crate dasar yang sudah menjadi dependensi `ducad-cloud`,
  `ducad-chat`, `ducad-assist`, dan `ducad-engine` (periksa tes layering
  `ducad-core/tests/layering`): baca env `DUCAD_DATA_DIR`, jatuh ke `$HOME/.ducad`.
- Di awal `main` iOS, sebelum thread apa pun dibuat, set `DUCAD_DATA_DIR` ke
  `apple_app_support_directory()/DUCAD`. `platform::data_dir()` memanggil fungsi
  yang sama.
- Ganti enam lokasi di D2. Tambah migrasi sekali jalan: bila berkas ada di lokasi
  lama dan tidak ada di lokasi baru, pindahkan.
- Ganti `let _ = ducad_cloud::save_account(..)` dengan penanganan galat yang
  menampilkan status.
- Kunci API sudah tersimpan di Keychain pada platform Apple (`ducad-chat/src/secrets.rs`); tidak ada yang perlu dipindah.
- Tes: dengan `DUCAD_DATA_DIR` sementara, simpan dan muat sesi, pengaturan chat.

**1.3 Picker yang benar (D3).** Tambah varian `OpenPurpose::{AvatarImage,
ChatImage, SvgInsert}`, arahkan tiga pemanggil ke `request_open`, dan pindahkan
kelanjutannya ke `open_picked`. Jadikan `pick_open_path` versi mobile privat
supaya pemanggil baru tidak salah pakai. Lanjutan: `PHPickerViewController`
untuk gambar dari Photos.

**1.4 Buka di DUCAD dan identitas berkas (D4, D5).**
- `apple/ios/Info.plist`: tambah `UTExportedTypeDeclarations` untuk
  `id.ducad.studio.document` (ekstensi `ducad`, conform `public.data` dan
  `public.content`) dan `CFBundleDocumentTypes` (`.ducad` sebagai `Owner`;
  STEP, STL, DXF sebagai `Alternate`).
- `SceneDelegate`: implementasikan `scene:openURLContexts:` dan baca
  `connectionOptions.URLContexts` di `scene:willConnectToSession:options:`.
  Kirim jalur lewat kanal seperti `PencilEvent`.
- Tahap 1 (wajib): `startAccessingSecurityScopedResource`, salin ke Documents
  dengan `unique_path`, `stopAccessing...`, buka salinannya. Tampilkan status
  "disalin ke DUCAD". `LSSupportsOpeningDocumentsInPlace` tetap `true`: bersama
  `UIFileSharingEnabled`, kunci itulah yang membuat folder Documents tampil di
  Files. Akibatnya URL yang datang selalu security-scoped dan menunjuk berkas
  asli, jadi penyalinan di atas wajib, bukan pilihan.
- Tahap 2 (opsional, terpisah): penyuntingan di tempat dengan bookmark
  security-scoped dan `NSFileCoordinator`.
- Untuk D4: setelah picker menyalin berkas, pindahkan salinan dari folder
  sementara ke Documents (`unique_path`) sebelum menjadi `current_file_path`,
  supaya "Simpan" menulis ke tempat yang terlihat pengguna.
- Tes: pemetaan ekstensi → `OpenPurpose` sebagai fungsi murni.

**1.5** Ekspor motion ke `documents_dir()` plus share sheet (D6). Konfirmasi
"buang perubahan?" pada dokumen baru bila `doc.dirty` (D7).

**Terima WP1:** ceklis B6.9–B6.12 lulus di perangkat, ditambah butir baru: dua
dokumen baru disimpan berurutan menghasilkan dua berkas; login bertahan setelah
tutup paksa; ketuk `.ducad` di Files membuka DUCAD.

---

### WP2 — Gestur dan Pencil

**2.1 Cubit sekali saja (T1).** Di `handle_navigation`
(`input/navigation.rs`): ambil `let multi = ui.input(|i| i.multi_touch());` di
awal; jalankan cabang `zoom_delta()` hanya bila `multi.is_none()`. Pastikan dulu
di sumber egui versi terkunci (`input_state`, `fn zoom_delta`) bahwa nilainya
memang memuat multi-sentuh.
Tes (`Rig`): dua sentuhan menjauh dengan faktor 1,2 mengubah jarak kamera
sebesar satu kali `zoom_at(1.2)`, bukan dua kali. Tes ini harus gagal sebelum
perbaikan.

**2.2 Dua jari memiliki kanvas (T2).**
- Tambah `DuCADApp::multi_touch_active(&self, ctx) -> bool` (`num_touches >= 2`).
- Saat benar: lewati orbit/pan seret-primer; lewati `handle_sketch_input`,
  `handle_drag_create`, rubber-band, dan `handle_ink_touch`.
- Pada frame transisi ke dua jari: batalkan gestur satu jari yang sedang jalan
  tanpa meninggalkan entri undo. Buat `cancel_in_progress_input()` yang memanggil
  pembatal yang sudah ada per tool (yang dipakai Esc) dan membuang coretan tinta
  aktif.
- Setelah jari terakhir terangkat, abaikan klik yang lahir dari pelepasan itu.
- Tes: seret satu jari mulai menggambar garis, jari kedua mendarat, keduanya
  lepas → nol entitas baru, tumpukan undo tidak berubah. Sama untuk tinta.

**2.3 Jenis sentuhan yang sebenarnya (T3).** `egui::Event::Touch` hanya membawa
`force`. Ambil `UITouch.type` langsung:
- `apple_ios.rs`: subkelas `UIGestureRecognizer` pengamat (`define_class!`,
  override `touchesBegan/Moved/Ended/Cancelled:withEvent:`), dipasang di view
  winit dengan `cancelsTouchesInView = false`, `delaysTouchesBegan/Ended = false`,
  dan selalu mengakhiri di `Failed`. Ia hanya memperbarui pencacah atomik
  `PENCIL_TOUCHES` dan `DIRECT_TOUCHES`, serta stempel waktu kontak Pencil terakhir.
- `platform.rs`: `pencil_touch_down() -> Option<bool>` (`None` di non-iOS).
- `MobileState::observe_touch_events`: pakai nilai platform bila `Some`, jatuh ke
  heuristik `force` bila `None`.
- `ink/input.rs:79`: ganti cek `force` dengan `self.mobile.pencil_touch_active`.
- Pastikan di perangkat bahwa `touchesBegan` recognizer tiba sebelum event
  winit pada frame yang sama; bila tidak, tahan keputusan satu frame.
- Tes: `observe_touch_events` dengan sumber platform tiruan; `Start` force 0
  dari Pencil tetap menghasilkan coretan.

**2.4 Penolakan telapak (T4).**
- Fungsi murni `touch_may_draw(mode, is_pencil, pencil_recent, cfg) -> bool`:
  Hanya Pencil → hanya Pencil; Hibrida dengan `palm_rejection` → jari ditolak
  selama Pencil menyentuh, sedang hover (`mobile.pencil_hover.is_some()`), atau
  menyentuh dalam 500 ms terakhir; Jari → selalu boleh.
- Panggil dari satu gerbang di awal jalur gambar, bukan per tool, supaya empat
  jalur di T4 tertutup sekaligus.
- Tampilkan lagi saklar `palm_rejection` di pengaturan sentuh; hubungkan
  `pressure_enabled` ke lebar coretan tinta atau hapus medannya.
- Tes tabel kebenaran `touch_may_draw`; perbarui `pencil_only_mode_ignores_finger_draw`.

**2.5 Gestur tambahan (P2).** Ketuk dua jari = undo, tiga jari = redo (hanya bila
tidak ada gerak > 10 pt dan durasi < 250 ms; tabrakan dengan "ketuk dua jari
mengaktifkan bidang" di `navigation.rs:124-150` harus diputuskan dulu). Pencil
Pro squeeze (`pencilInteraction:didReceiveSqueeze:`) membuka palet tool di posisi
hover.

**Terima WP2:** B6.1, B6.3, B6.5, B6.13 lulus; cubit terasa 1:1 dengan jari;
sepuluh kali cubit saat tool Line aktif tidak menghasilkan garis.

---

### WP3 — Paritas tanpa keyboard

**3.1 Tombol HUD untuk aksi yang hilang (K1–K3, K7).** Perluas HUD sketsa yang
sudah menampilkan selesai/batal untuk Spline dan Line
(`overlay/dimensions.rs:2331-2341`) ke: Pen (Selesai → `pen_finish`, Mundur →
`pen_undo_node`, Batal), NodeEdit (Hapus node → `node_edit_delete_selected`),
Freehand (Terima → `freehand_accept`, Tolak), Polygon/Slot (Batal). Tampil di
semua platform ketika `touch_first`, tinggi 44 pt.

**3.2 Modifier lengket (K4, K6).** Satu tombol toggle di context bar:
"Pilih banyak" saat tool Pilih, "Bebas/kekang" saat tool yang memakai Shift.
Simpan sebagai `self.sticky_modifier: bool`; buat
`effective_modifiers(&self, ctx) -> egui::Modifiers` yang meng-OR-kan `shift`,
dan ganti pembacaan `modifiers.shift`/`command` di lokasi K4 dan K6 dengannya.
Alternatif untuk pilih-banyak di 3D: tekan-lama memulai mode pilih-banyak.

**3.3 Geser halus (K5).** Pad panah kecil di context bar saat ada seleksi dan
`touch_first`, memanggil jalur yang sama dengan tombol panah.

**3.4** Sembunyikan petunjuk pintasan saat `touch_first` dan tidak ada keyboard
fisik (X3). Ganti penangan `secondary_clicked()` polos dengan `context_menu`
atau tambahkan tombol (T5). Label teks di bawah ikon rail sebagai opsi, atau
tooltip pada tekan-lama (T6).

**Terima:** setiap perintah di `input/shortcuts.rs` bisa dicapai tanpa keyboard.
Buat tes yang mendaftar semua perintah dan menuntut masing-masing punya jalur
palet atau tombol; pengecualian ditulis eksplisit.

---

### WP4 — Tata letak

**4.1 Safe area empat sisi (L1).** Periksa dulu apakah egui versi terkunci sudah
menyediakannya (`ctx.content_rect()` vs `ctx.viewport_rect()`; log keduanya di
perangkat). Bila sudah: ganti semua penambat ke `screen_rect()` dengan
`content_rect()` dan hapus `safe_area_top`. Bila belum: ganti `safe_area_top()`
dengan `safe_area_insets() -> SafeInsets { top, left, bottom, right }` dari
`view.safeAreaInsets()`, hitung satu `chrome_rect` per frame di `app.rs`, dan
tambatkan semua panel mengambang ke sana. Desktop: nol. Tes: dengan inset
tiruan, rect pil zoom dan HUD berada di dalam `chrome_rect`.

**4.2 Target sentuh (L2, L3).**
- Satu fungsi `apply_visuals(&mut self, ctx)` di `app.rs` yang selalu memanggil
  `apply_with_touch(ctx, self.theme, self.effective_touch_target())`; ganti lima
  pemanggil `apply_theme` (`app.rs:588,2346`, `shortcuts.rs:548`, `menus.rs:162`).
  `effective_touch_target()` = 44 bila `touch_first`, selain itu 28.
- Simpan `TouchDesignMode` di `UserPrefs` (`cloud_ui.rs:34-38`).
- Rail, header, context bar, HUD: ganti konstanta 28/30 dengan nilai dari
  `ui.spacing().interact_size.y`. Sisi tombol rail minimal 44 pt saat sentuh;
  ikon boleh tetap 18 pt dengan padding lebih besar.
- Tes yang ada di `top_bar.rs` (tinggi header) diperluas: pada target 44, setiap
  widget interaktif header, rail, dan context bar berukuran ≥ 44 di sumbu pendek.

**4.3 Keyboard sistem (L5).** Amati `UIKeyboardWillChangeFrameNotification` di
`apple_ios.rs`, simpan tinggi tumpang-tindih, ekspos `platform::keyboard_inset()`.
Kurangi `chrome_rect.bottom`; untuk jendela/popup yang memuat `TextEdit` fokus,
geser agar rect kolom berada di atas inset.

**4.4 Jendela bisa diubah ukurannya (L4).** Hapus `UIRequiresFullScreen`. Daftar
orientasi iPad menjadi keempatnya. Set ukuran minimum scene di
`scene:willConnectToSession:` lewat `windowScene.sizeRestrictions.minimumSize`
(usul 768 × 600). Pada lebar < 780 pt: rail menjadi satu kolom yang bisa
digulir, sidebar chat menjadi lembar penuh, laci menjadi overlay. Uji di Split
View, Slide Over, Stage Manager. Multi-jendela tetap mati.

**4.5 Skala UI (L6).** Pengaturan "Ukuran antarmuka" (90–130%) lewat
`ctx.set_zoom_factor`, disimpan di `UserPrefs`.

**Terima WP4:** B6.2, B6.4, B6.8 lulus di iPad 11" potret dan lanskap, dan di
Split View 1/2.

---

### WP5 — Performa dan baterai

Ukur dulu, baru ubah. Tanpa angka dasar, paket ini tidak boleh dimulai.

**5.0 Angka dasar.** Tambah HUD debug (ms CPU per frame, jumlah repaint per
detik, memori resident) di balik saklar pengembang. Catat di
`docs/PERF_BASELINE.md` untuk tiga model contoh di satu iPad: diam, orbit,
seret sketsa, mode foto. Gunakan Instruments (Time Profiler, Metal System Trace).

**5.1 Cache geometri antar-frame (F1).** Beri `build_body_edge_lines` dan
`build_combined_body_mesh` kunci revisi (revisi dokumen + set seleksi + flag
tampilan). Bangun ulang hanya saat kunci berubah; kamera tidak termasuk kunci.
Tes: dua frame berurutan tanpa perubahan memanggil pembangun nol kali (pencacah
panggilan di balik `cfg(test)`).

**5.2 Repaint berjeda (F2).** `request_repaint_after(100 ms)` saat menunggu OAuth
dan impor. Perluas pola `tests/no_per_frame_request_focus.rs` untuk melarang
`request_repaint()` tanpa syarat di jalur tunggu.

**5.3 Suhu dan daya (F3).** Amati `NSProcessInfoThermalStateDidChangeNotification`
dan `NSProcessInfoPowerStateDidChangeNotification`; ekspos
`platform::power_hint() -> {Normal, Constrained, Critical}`. `Constrained`:
separuh sampel mode foto dan resolusi 768. `Critical`: jeda path tracer dengan
status yang menjelaskan sebabnya.

**5.4 Latar belakang (F6).** Amati `UISceneDidEnterBackground` /
`WillEnterForeground`; saat di latar hentikan path tracer dan jangan meminta
repaint. Reproduksi dulu: mode foto berjalan, tekan Home, buka lagi setelah 30 s.

**5.5 Lain-lain.** Batasi thread `union_all` di mobile ke
`available_parallelism() - 2`, minimal 2 (F5). Set `power_preference` dan present
mode secara eksplisit di `native_options` setelah diukur (F4). Perluas
`trim_memory` (`mobile.rs:254`): buang cache mesh dan tekstur mode foto, dan
jangan mematikan Liquid Glass secara permanen tanpa memberi tahu pengguna.

**Terima:** angka 5.0 diulang; orbit pada model contoh terbesar tidak lebih
lambat, dan CPU saat diam turun terukur. Tanpa perbaikan terukur, perubahan
tidak digabung.

---

### WP6 — Rapikan fitur desktop

- Saring perintah palet dengan `platform::is_mobile()`: Agent Bridge, CLI chat,
  "Buka di slicer" (X1, X2). Di iPad, ganti yang terakhir dengan "Bagikan STL…"
  lewat share sheet.
- Seret-lepas berkas dari Files (`UIDropInteraction`) ke kanvas → `open_picked`.
- Keyboard fisik: `UIKeyCommand` dengan `discoverabilityTitle` agar tahan ⌘
  menampilkan daftar pintasan.
- VoiceOver tetap ditunda (AccessKit belum punya adapter iOS); catat di `TABLET.md`.

---

### WP7 — Uji perangkat

Matriks minimum: satu iPad dengan Pencil 2 atau Pro, dan satu iPad tanpa
ProMotion; iPadOS rilis terbaru dan satu di bawahnya; lanskap, potret, Split View.

- Jalankan seluruh B6 di `docs/CEKLIS_UJI_GUI.md` setelah tiap paket; tambahkan
  butir baru yang disebut di kriteria terima.
- Catat model iPad, versi iPadOS, dan nomor build TestFlight di setiap hasil.
- Butir **[perangkat]** di bagian 3 (D2, F6, urutan event 2.3, safe area 4.1)
  diselesaikan sebagai temuan tertulis sebelum kodenya diubah.

---

### WP8 — iPhone dan UI responsif

**Keadaan sekarang.** Build hanya untuk iPad: `TARGETED_DEVICE_FAMILY = 2` di
`DUCAD.xcodeproj/project.pbxproj:317,348`. Binary-nya sama
(`aarch64-apple-ios`), `apple/ios/Info.plist` sudah punya daftar orientasi
iPhone, dan katalog ikon sudah memuat ukuran iPhone. Jadi yang menghalangi
bukan build, melainkan tata letak: DUCAD belum pernah dijalankan di layar
selebar 393 pt. **[kode]** untuk semua rujukan di paket ini; tidak ada yang
diuji di iPhone atau simulator.

**Sifat chrome yang menentukan rancangan.** Kanvas selalu selebar layar
(`CentralPanel` tanpa frame, `app.rs:2190`); semua chrome mengambang di atasnya
dan ditambatkan dari satu `screen_rect` yang dihitung di `app.rs:2170`. Karena
itu UI responsif cukup dikerjakan sebagai satu keputusan tata letak per frame
yang dibaca semua panel, bukan penulisan ulang panel.

**Prasyarat.** WP4.1 (safe area empat sisi), WP4.2 (target 44 pt), dan WP3.1
(tombol HUD) harus selesai. WP1 dan WP2 harus selesai sebelum build iPhone
dibagikan ke penguji.

**Keputusan yang tidak bisa dibatalkan.** Begitu satu versi dengan dukungan
iPhone dirilis di App Store, Apple tidak mengizinkan dukungan itu dicabut.
Seluruh WP8 dikerjakan dan diuji lewat TestFlight internal; perubahan 8.1 baru
masuk rilis publik setelah 8.8 lulus dan pemilik produk menyetujui.

#### 8.1 Konfigurasi build

- `TARGETED_DEVICE_FAMILY = "1,2"` di pbxproj (Debug dan Release target iOS).
  `generate_project.py:409,435` sudah menulis nilai itu; setelah WP0 B3 keduanya
  harus sama.
- `apple/ios/Info.plist`, `UISupportedInterfaceOrientations` (iPhone):
  `Portrait`, `LandscapeLeft`, `LandscapeRight`. Sudah begitu; jangan tambahkan
  `PortraitUpsideDown` untuk iPhone.
- `Info.plist.template` (bundle simulator): `UIDeviceFamily` menjadi `1` dan `2`,
  atau selesaikan WP0 B3 lebih dulu supaya templat itu hilang.
- `build_ipad.sh`: `do_run_sim` memilih simulator dengan `grep -i 'iPad'`. Tambah
  opsi `--iphone` yang mencari `iPhone`; `--sim-name` sudah berfungsi untuk nama
  eksplisit. Di `verify_archive`, tambahkan pemeriksaan `UIDeviceFamily` arsip
  terhadap nilai yang diharapkan supaya perubahan keluarga perangkat tidak lolos
  tanpa sengaja. Nama script tidak diubah.
- App Store Connect: screenshot iPhone 6,9" wajib begitu keluarga perangkat
  memuat iPhone.
- Gestur tepi sistem bertabrakan dengan seretan di kanvas. Minta sistem menunda
  gestur tepi bawah (`preferredScreenEdgesDeferringSystemGestures`) dan
  menyembunyikan indikator home saat menggambar
  (`prefersHomeIndicatorAutoHidden`). winit punya `WindowExtIOS` untuk ini;
  periksa apakah eframe memberi akses ke jendela winit, dan bila tidak, lakukan
  lewat view controller di `apple_ios.rs`. **[perangkat]**

**Menyalakan iPhone.** `TARGETED_DEVICE_FAMILY` di repo tetap `2`, jadi build
biasa hanya untuk iPad. `./build_ipad.sh publish --iphone` membangun satu build
`1,2` untuk TestFlight internal; `./build_ipad.sh run-sim --iphone` menjalankan
simulator iPhone. Setelah pemilik produk menyetujui rilis publik, ubah nilainya
menjadi `"1,2"` di `project.pbxproj` **dan** `generate_project.py` dalam satu
commit. Langkah itu tidak bisa dibatalkan setelah versinya terbit di App Store.

#### Catatan pelaksanaan WP8

- Kelas `CompactHeight` berlaku untuk area yang tingginya < 500 pt dan lebih
  lebar dari tingginya. iPhone SE lanskap tinggal 549 pt setelah safe area,
  jadi ambang lebar 600 saja salah menebaknya sebagai potret.
- Rail kanan dilebur ke menu "⋯" di lanskap juga, bukan hanya di potret.
- Panel berat memakai lembar `Full`, bukan halaman terpisah.
- Kursor berjarak hanya berlaku saat menyeret lebih dari 10 pt; ketukan tetap
  tepat di jari. Penandanya garis silang, tanpa kaca pembesar.
- Lembar diseret dari kepalanya; menyeret isi yang sudah di puncak tidak
  menggerakkan lembar.
- Gestur tepi bawah ditunda hanya di iPhone. Indikator home tidak disembunyikan.
- Lembar gambar: tutup dan ekspor selalu tampak, alat lain digulir menyamping;
  penyuntingannya belum dibatasi (bagian dari 8.6).
- Brief Studio fase hasil digulir menyamping karena tiga kolomnya tidak muat.
- Teks tutorial masih menyebut letak tombol versi layar lebar ("baris ikon di
  kanan bawah"). Di ponsel tombol itu ada di menu "⋯", yang ikut disorot.
- 8.7: bawaan Render Foto iPhone 768 px/96 sampel sudah ada sejak WP5. Ambang
  peringatan model besar belum ada karena butuh ukuran memori dari perangkat.

#### 8.2 Kelas tata letak: satu keputusan per frame

Tambah `crates/ducad-ui/src/layout.rs`:

```rust
/// Ditentukan dari ukuran area isi (poin, setelah safe area), BUKAN dari
/// jenis perangkat: iPad di Slide Over dan jendela desktop sempit mendapat
/// tata letak yang sama dengan iPhone, sehingga bisa diuji di macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutClass {
    /// Lebar < 600: iPhone potret, iPad Slide Over.
    Compact,
    /// Lebar >= 600 dan tinggi < 500: iPhone lanskap.
    CompactHeight,
    /// Selain itu: iPad, desktop.
    Regular,
}

pub fn layout_class(content: egui::Vec2) -> LayoutClass { /* murni */ }

/// Rect tiap wilayah chrome untuk frame ini. Dihitung sekali di `app.rs`,
/// dibaca semua panel. Tidak ada panel yang menghitung posisinya sendiri
/// dari `screen_rect`.
pub struct ChromeLayout {
    pub class: LayoutClass,
    pub content: egui::Rect,   // layar dikurangi safe area dan keyboard
    pub header: egui::Rect,
    pub tool_strip: egui::Rect,
    pub context_bar: egui::Rect,
    pub sheet_max: egui::Rect, // batas lembar bawah / samping
    pub viewcube: egui::Rect,
    pub touch_target: f32,
}

pub fn chrome_layout(content: egui::Rect, class: LayoutClass, icon: f32) -> ChromeLayout;
```

- Ambang 600 dan 500 pt adalah usulan. iPhone yang beredar: potret 375–440 ×
  667–956, lanskap sebaliknya; Slide Over iPad 320–375. Pastikan iPad 11" potret
  (834 pt) jatuh ke `Regular`.
- Ganti `is_ipad: bool` (`app.rs:2220,2266,2283`, `top_bar.rs:191,225`) dan
  breakpoint lepas (`top_bar.rs:225-226`) dengan `LayoutClass`. `touch_first`
  tetap ada untuk keputusan input, bukan tata letak.
- Jenis perangkat hanya dipakai untuk bawaan input (8.5):
  `platform::device_idiom() -> {Phone, Pad, Desktop}` dari
  `UIDevice.userInterfaceIdiom`.
- **Uji di macOS tanpa perangkat:** baca env `DUCAD_WINDOW=393x852` di
  `native_options` (`lib.rs:100-108`) untuk ukuran jendela awal, dan
  `DUCAD_SAFE_AREA=59,0,34,0` untuk inset tiruan. Tambah target
  `make run-phone` dan `make run-phone-landscape`. Ini jalur kerja utama paket
  ini; simulator dan perangkat untuk konfirmasi.

#### 8.3 Komponen baru: lembar bawah

Laci kanan berlebar tetap 260 pt (`theme.rs:21`, dipakai
`feature_tree_drawer.rs:355`, `items_drawer.rs:330`) dan sidebar chat minimal
280 pt (`chat_panel.rs:1238`). Di layar 393 pt keduanya menutup kanvas. Buat
satu komponen pengganti untuk `Compact`:

- `crates/ducad-ui/src/bottom_sheet.rs`: `BottomSheet::show(ctx, id, layout, state, |ui| ...)`.
- Tiga detent: `Peek` (pegangan + judul, 64 pt), `Half` (50% tinggi isi),
  `Full` (sampai di bawah header). Seret pegangan untuk pindah; lepas menjepret
  ke detent terdekat dengan memperhitungkan kecepatan. Ketuk di kanvas saat
  `Half` menurunkan ke `Peek`.
- Isi bisa digulir; gulir ke atas pada posisi teratas menyeret lembar.
- Hanya satu lembar terbuka: `enum ActiveSheet { None, FeatureTree, Items,
  History, Planes, Lighting, Cmf, Assembly, Account, Chat, ... }` di `DuCADApp`,
  menggantikan flag buka/tutup per laci saat `Compact`.
- Lembar menghormati `layout.content` (safe area bawah dan keyboard).
- Di `CompactHeight` komponen yang sama tampil sebagai lembar samping kanan
  selebar `min(320, 45% lebar)`, tinggi penuh, dengan detent tertutup/terbuka.
- Logika detent (posisi + kecepatan → detent) sebagai fungsi murni dengan tes.

Isi laci tidak ditulis ulang: fungsi `show` yang ada dipanggil di dalam lembar,
dan `set_min_width/set_max_width(DRAWER_W)` diganti lebar dari `ui.available_width()`.

#### 8.4 Adaptasi per komponen

| Komponen | `Regular` (sekarang) | `Compact` (potret) | `CompactHeight` (lanskap) |
|---|---|---|---|
| Top bar (`top_bar.rs`) | Baris penuh; ringkas < 920 pt | Nama dokumen terpotong, undo/redo, tombol "⋯"; semua lainnya masuk menu "⋯" yang sudah ada | Sama dengan potret, tinggi 44 pt |
| Rail tool kiri (`left_toolbar.rs`) | Kolom vertikal | Strip horizontal bisa digulir di bawah, di atas safe area; tool aktif selalu digulir ke tampak | Kolom vertikal satu lajur bisa digulir, di dalam inset kiri |
| Rail kanan (`rail_square_btn`) | Kolom vertikal | Dilebur ke menu "⋯" dan pegangan lembar | Kolom vertikal di dalam inset kanan |
| Laci (feature tree, items, history, planes, lighting, CMF, assembly, account) | Panel 260 pt | Lembar bawah (8.3) | Lembar samping (8.3) |
| Chat (`chat_panel.rs`) | Sidebar ≥ 280 pt, menggeser chrome | Lembar `Full`; `reserved_width` = 0 | Lembar samping; `reserved_width` = 0 |
| Context bar (`context_bar.rs`) | Pil mengambang | Satu baris bisa digulir horizontal tepat di atas strip tool; tidak membungkus | Pil di tengah bawah, `max_width` dari layout |
| HUD sketsa dan masukan dimensi (`sketch_hud.rs`, `overlay/dimensions.rs`) | Dekat kursor / pita header | Ditambatkan di bawah header, lebar penuh dikurangi margin | Sama |
| Keypad ringkas (`compact_keyboard.rs`) | Di samping kolom | Ditambatkan di bawah, lebar penuh, menggantikan strip tool selama aktif | Di sisi kanan, tinggi penuh |
| ViewCube (`viewcube.rs`, `size = 54`) | Kanan atas | `size` 40, kanan atas di bawah header | `size` 40 |
| Pil zoom (`app.rs:4056`) | Kiri bawah | Disembunyikan; cubit dan ketuk-ganda "muat semua" cukup | Disembunyikan |
| Jendela `egui::Window` (26 di `app.rs`, plus dialog di `ducad-ui`) | Ukuran bebas | Pembungkus `responsive_window()`: lebar `content.width() - 16`, tinggi maksimal sisa di atas keyboard, isi digulir, tidak bisa diseret | Sama, lebar maksimal 520 |
| Palet perintah (`command_palette.rs`) | Tengah | Lebar penuh, menempel di bawah header | Sama |
| Onboarding (`onboarding.rs`) | Kartu + sorotan target | Kartu sebagai lembar `Peek`/`Half`; sorotan mengikuti rect baru | Sama |
| Panel berat: Sim, Verify, Checks, Industry, Review, Brief Studio, Mass Properties | Panel mengambang | Halaman layar penuh dengan tombol kembali (lihat 8.6) | Sama |
| Lembar gambar (`drawing_sheet_view.rs`) | Tampilan penuh | Lihat dan ekspor saja (lihat 8.6) | Sama |

Anggaran vertikal potret pada iPhone 393 × 852 dengan inset 59 atas dan 34
bawah: header 44, strip tool 52, context bar 48 saat ada seleksi. Kanvas bebas
minimal 560 pt. Saat keypad tampil, kanvas bebas minimal 300 pt; bila kurang,
keypad menutup strip tool, bukan kanvas.

Aturan untuk semua komponen:
1. Posisi dan lebar berasal dari `ChromeLayout`. Cari dan hapus setiap
   `screen_rect.max.x - <angka>` dan lebar tetap di jalur chrome.
2. Tidak ada teks yang dipotong tanpa elipsis; tidak ada gulir horizontal
   kecuali di strip tool dan context bar.
3. Setiap kontrol interaktif ≥ 44 pt di sumbu pendek.
4. Perubahan kelas saat rotasi tidak menutup dokumen, tidak membuang seleksi,
   dan tidak menutup lembar yang sedang dibuka (lembar bawah ↔ lembar samping).

#### 8.5 Input di iPhone

- Tanpa Pencil: bawaan `TouchDesignMode` = mode jari ketika
  `device_idiom() == Phone`; sembunyikan mode Hanya Pencil dan pengaturan
  Pencil. `install_pencil_bridge` boleh tetap dipasang (tidak berefek).
- Jari menutupi titik yang digambar. Tambah kursor berjarak: saat tool gambar
  aktif dan input dari jari, titik aktif digeser 40 pt ke atas jari dan kaca
  pembesar kecil menampilkan area snap. Terapkan lewat satu fungsi
  `effective_pointer(pos, is_pencil, class)` yang dipanggil di gerbang input
  sketsa; jangan ubah tiap tool. Bisa dimatikan di pengaturan.
- Toleransi pilih dan snap mengikuti `touch_config` (ceklis B6.2 menyebut 14 px);
  pastikan nilainya dalam poin, bukan piksel.
- Gestur WP2 berlaku tanpa perubahan.

#### 8.6 Cakupan fitur di iPhone

Ini keputusan produk; usulan bawaan di bawah. Pelaksana meminta persetujuan
sebelum menyembunyikan fitur.

- **Penuh:** buka/simpan/ekspor/bagikan, navigasi 3D, ukur dan inspeksi,
  sketsa dan kekangan, extrude/revolve/fillet/boolean, pohon fitur, chat AI.
- **Halaman layar penuh:** Sim, Verify, Checks, Industry, Review, Mass
  Properties, pengaturan.
- **Lihat saja:** lembar gambar (tampil, geser, zoom, ekspor PDF; tanpa
  penyuntingan tampilan dan dimensi).
- **Tidak ada:** Brief Studio, assembly mate baru (melihat assembly tetap bisa),
  Agent Bridge, CLI chat.

Perintah yang tidak ada disaring dari palet lewat satu fungsi
`command_available(cmd, idiom, class)`, digabung dengan saringan WP6.

#### 8.7 Memori dan performa

iPhone lebih cepat ditutup sistem daripada iPad. Setelah WP5.0 ada:
- Bawaan mode foto untuk `Phone`: 768 px dan 96 sampel (`photo_mode.rs:32-40`).
- Ukur memori puncak untuk tiga model contoh; tetapkan ambang peringatan
  "model besar" sebelum impor STEP/STL.
- Pastikan `trim_memory` benar-benar menurunkan memori resident di iPhone.
- Rotasi tidak boleh membangun ulang mesh atau tekstur; hanya `ChromeLayout`.

#### 8.8 Tes dan kriteria terima

Otomatis (jalan di macOS):
- `layout_class` untuk tabel ukuran: 320×568, 375×667, 393×852, 440×956,
  667×375, 852×393, 956×440, 834×1194, 1194×834, 1640×900.
- Tes invarian tata letak lewat `Rig`: untuk tiap ukuran di atas dan tiap
  keadaan (diam, sketsa aktif dengan seleksi, lembar `Half`, keypad tampil,
  chat terbuka), jalankan dua frame lalu tuntut:
  1. semua rect chrome berada di dalam `layout.content`;
  2. tidak ada dua wilayah chrome yang tumpang tindih, kecuali lembar di atas
     strip tool saat `Full`;
  3. kanvas bebas ≥ ambang di 8.4;
  4. setiap widget interaktif chrome ≥ 44 pt.
  Untuk ini chrome mencatat rect-nya ke pendaftar per frame (`ChromeRects`,
  disimpan di data sementara egui). Periksa dulu apakah `ui_lock.rs` sudah
  mengumpulkan rect chrome yang bisa dipakai ulang.
- Tes detent lembar bawah dan `effective_pointer`.
- Tes rotasi: ubah ukuran `Rig` dari 393×852 ke 852×393 dengan lembar terbuka
  dan seleksi aktif; keduanya bertahan.

Manual, ceklis baru **B8** di `docs/CEKLIS_UJI_GUI.md`:

| # | Yang diuji |
|---|---|
| B8.1 | iPhone potret: buat sketsa persegi, beri dimensi lewat keypad, extrude, simpan dengan nama, semuanya satu tangan |
| B8.2 | iPhone lanskap: alur yang sama; tidak ada kontrol di bawah Dynamic Island atau indikator home |
| B8.3 | Putar perangkat saat lembar pohon fitur terbuka dan ada seleksi: keduanya bertahan |
| B8.4 | Setiap laci terbuka sebagai lembar, bisa diseret ke tiga detent, kanvas tetap bisa diorbit saat `Peek` |
| B8.5 | Chat: keyboard sistem tidak menutup kolom ketik; kirim pesan; tutup lembar |
| B8.6 | Seret dari tepi bawah saat menggambar tidak memicu pindah aplikasi pada percobaan pertama |
| B8.7 | Kursor berjarak: titik snap terlihat di atas jari; garis berakhir di titik yang ditunjuk kaca pembesar |
| B8.8 | Buka `.ducad` dari Files dan dari lampiran Mail |
| B8.9 | Model contoh terbesar: buka, orbit 30 detik, mode foto sampai selesai; aplikasi tidak ditutup sistem |
| B8.10 | iPad Slide Over dan Split View 1/3 memakai tata letak `Compact` yang sama dan lulus B8.1 |

Perangkat minimum: satu iPhone berlayar kecil (375 pt) dan satu berlayar besar
dengan Dynamic Island.

**Terima WP8:** semua tes otomatis lulus; B8 lulus di kedua iPhone dan di iPad
Slide Over; seluruh B6 tetap lulus di iPad (tidak ada regresi `Regular`); satu
build `1,2` beredar di TestFlight internal minimal satu minggu tanpa laporan
crash baru sebelum diusulkan ke rilis publik.

**Urutan di dalam WP8:** 8.2 → 8.3 → 8.4 (top bar, strip tool, laci, context
bar, lalu sisanya) → 8.5 → 8.6 → 8.7 → 8.1 → 8.8. Konfigurasi build (8.1)
sengaja belakangan: sampai tata letak siap, semua pekerjaan bisa dilakukan dan
diuji di macOS dengan `make run-phone`, dan tidak ada risiko build iPhone yang
belum layak ikut terunggah.

---

## 5. Ketergantungan

```
WP0 B1 ──► semua uji perangkat (tanpa TestFlight tidak ada build untuk diuji)
WP0 B2 ──► WP0 B1 di mesin ber-Xcode selain clang 21
WP1.2  ──► harus sebelum rilis publik pertama (migrasi data makin mahal)
WP2.3  ──► WP2.4 (penolakan telapak butuh jenis sentuhan yang benar)
WP4.1  ──► WP4.3, WP4.4 (semua memakai chrome_rect)
WP4.2  ──► WP3.1 (tombol HUD baru memakai ukuran target)
WP5.0  ──► WP5.1–5.5, WP8.7
WP4.1, WP4.2, WP3.1 ──► WP8 (ChromeLayout dibangun di atas chrome_rect dan target 44 pt)
WP1, WP2 ──► build iPhone pertama untuk penguji
WP8.2–8.7 ──► WP8.1 (keluarga perangkat diubah paling akhir)
```

WP1, WP2, dan WP4 tidak saling bergantung dan bisa dikerjakan paralel oleh
pelaksana berbeda; ketiganya menyentuh `app.rs`, jadi jaga PR tetap kecil.

## 6. Selesai berarti

1. Satu build terunggah lewat `./build_ipad.sh` dan tampil di TestFlight.
2. Semua P0 dan P1 di bagian 3 tertutup, masing-masing dengan tes otomatis atau
   butir ceklis B6 yang dicentang beserta model perangkat.
3. `docs/TABLET.md` menggambarkan keadaan sebenarnya; setiap hal yang masih
   ditunda tertulis sebagai ditunda.
4. Gerbang di bagian 2 butir 6 lulus, termasuk lane CI iOS.

Untuk iPhone, selesai diukur terpisah lewat kriteria terima WP8. Butir 1–4 di
atas bisa tercapai dan dirilis untuk iPad tanpa menunggu WP8.
