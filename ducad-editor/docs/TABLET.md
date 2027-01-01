# DUCAD di tablet: iPadOS & Android

> **Status 0.8.x:** Target Android (`crates/ducad-android`) **dihentikan sementara** dari target rilis aktif (tanpa lane CI atau perangkat uji). Penolakan telapak dan tekanan Pencil bisa dimatikan lewat palet perintah.

Dokumen ini mencatat **gap antara shell native (Swift/UIKit, Kotlin) dan
egui/eframe** untuk DUCAD di tablet, apa yang sudah ditutup di kode, dan
apa yang sengaja ditunda. Satu basis kode Rust dipakai di semua platform;
tidak ada UI Swift/Kotlin selain shell minimal.

## Arsitektur

| Lapisan | iPadOS | Android |
|---|---|---|
| Entry point | binary `ducad` (winit memanggil `UIApplicationMain` sendiri) | `crates/ducad-android` → `libducad_android.so`, dimuat `GameActivity` (`android/app`) |
| Rendering | wgpu → Metal | wgpu → Vulkan (fallback GLES) |
| Kernel | SolidCraft/truck (Rust murni — tanpa cmake/pre-build C++) | sama (tanpa NDK C++) |
| Integrasi OS | `ducad-app/src/apple_ios.rs` (objc2) | `android/app/.../MainActivity.kt` (refresh rate, edge-to-edge) |
| Keputusan platform | `ducad-app/src/platform.rs` (`is_mobile`, `touch_first`, `data_dir`, `documents_dir`, `autosave_path`) | sama |
| Perilaku tablet | `ducad-app/src/mobile.rs` (autosave, picker asinkron, Pencil, peringatan memori) | sama |

Perintah:

```bash
./build_ipad.sh check | run-sim | ipa | publish     # iPad
./build_ipad.sh run-sim --iphone                    # simulator iPhone
make run-phone | run-phone-landscape                # tata letak ponsel di desktop
make android-check | android-so | android-apk       # Android (cargo-ndk + Gradle)
```

## Gap native vs egui dan statusnya

| Area | Native memberi | Status di DUCAD |
|---|---|---|
| Keyboard lunak | `UITextField` / `EditText` | **Sudah ada lewat winit**: egui meminta IME saat `TextEdit` fokus → winit iOS `becomeFirstResponder` (`UIKeyInput`), Android `show_soft_input`. Perlu uji B6.8/B7.3. |
| Files.app / SAF | document picker, iCloud, share sheet | **iPad: selesai** — `UIDocumentPickerViewController` untuk Buka/Impor; berkas `.ducad` dari luar (picker maupun "Buka di DUCAD" lewat `scene:openURLContexts:`) disalin ke folder Dokumen DUCAD tanpa menimpa, `UIActivityViewController` otomatis setelah ekspor. **Android: ditunda** — Buka memakai berkas terbaru di `Android/data/<paket>/files`; SAF butuh jembatan JNI (`ACTION_OPEN_DOCUMENT`). |
| Siklus hidup | `didEnterBackground`, `onPause`, state restoration | **Selesai** — eframe `persistence` → `App::save` saat OS menidurkan app (+ tiap 20 s di tablet) menulis `autosave.ducad` di `data_dir`; dipulihkan saat start; dihapus saat simpan eksplisit. |
| Peringatan memori | `didReceiveMemoryWarning`, `onTrimMemory` | **iPad: selesai** — observer `NSNotificationCenter` → `platform::signal_memory_warning` → `trim_memory` (cache tinta, pratinjau fillet, gambar egui, Liquid Glass). **Android: ditunda** (eframe membuang `Event::MemoryWarning`; perlu callback Kotlin). |
| Apple Pencil | hover, ketuk ganda, squeeze, latensi rendah | **Selesai**: tekanan (sudah lewat winit), ketuk ganda (`UIPencilInteraction` → tool ↔ Pilih + haptik), hover (`UIHoverGestureRecognizer` → hit-test sebelum sentuh). Squeeze membuka palet perintah; barrel roll ditunda. **Gerbang sentuhan** (`input/touch_router.rs`): Pencil mengalahkan telapak yang lebih dulu mendarat, jari dalam 0,5 s setelah Pencil diangkat tidak menggambar, dua jari membatalkan gambar satu jari, ketuk dua/tiga jari = urungkan/ulangi. |
| Stylus Android | tekanan, tombol S Pen, palm rejection per pointer | Tekanan lewat winit. Tombol stylus & `TOOL_TYPE_STYLUS` ditunda (JNI). |
| Performa/baterai | Metal/Vulkan langsung | Liquid Glass GPU **mati bawaan di tablet** (`platform::glass_gpu_default`), bisa dinyalakan di ⚙. egui hanya menggambar saat ada event. Android meminta refresh rate tertinggi (`preferredDisplayModeId`). |
| Tata letak | `safeAreaLayoutGuide`, `keyboardLayoutGuide`, size class | **Selesai** — safe area empat sisi dan keyboard sistem masuk ke `RawInput::safe_area_insets` (`apply_window_insets` di `app.rs`); semua panel ditambatkan ke `layout.content`. Kelas ukuran dan target sentuh 44 pt diputuskan sekali per frame di `ducad-ui/src/layout.rs`. Coba di desktop: `DUCAD_SAFE_AREA=59,0,34,0` (atas, kiri, bawah, kanan) dan `DUCAD_TOUCH=1`. |
| Ponsel dan jendela sempit | size class | **Selesai, belum diuji di perangkat** — `layout.rs` memilih `Compact`, `CompactHeight`, atau `Regular`; iPad Slide Over memakai tata letak yang sama. Semua laci tampil lewat satu `BottomSheet` (`ducad-ui/src/bottom_sheet.rs`), diatur `ducad-app/src/phone_layout.rs`. Jendela baru: panggil `.fit_phone(ctx)`; dialog: `dialog_width` dan `phone_scroll`. Dijaga `phone_tests.rs` (enam ukuran layar). Build App Store masih khusus iPad. |
| Aksi tanpa keyboard | — | **Selesai** — strip tombol kontekstual (`touch_keys_ui.rs`, `ducad-ui/src/touch_keys.rs`): selesai/mundur/batal, hapus node, geser 1 mm, dan modifier lengket pengganti Shift/⌘. Baca modifier lewat `ducad_ui::extend_held` / `angle_held`, dan klik kanan lewat `alt_clicked`, bukan langsung dari `i.modifiers`. |
| Suhu, daya, latar belakang | `thermalState`, Low Power Mode, `didEnterBackground` | **Selesai** — `platform::power_hint()` (`Normal`/`Constrained`/`Critical`) menurunkan resolusi dan sampel Render Foto atau menjedanya; kerja GPU foto berhenti di latar. Belum diuji di perangkat (B6.33–B6.34). |
| Keyboard fisik | `UIKeyCommand` | **Selesai, belum diuji di perangkat** — winit iOS hanya meneruskan teks dan Backspace, jadi pintasan di `key_commands.rs` didaftarkan sebagai `UIKeyCommand` lalu disuntikkan sebagai event egui. Pintasan baru harus ditambahkan di sana juga. |
| Seret-lepas berkas | `UIDropInteraction` | **Selesai, belum diuji di perangkat** — berkas disalin ke folder Dokumen DUCAD lalu dibuka lewat jalur yang sama dengan "Buka di DUCAD". |
| UIScene / multi-jendela | Stage Manager multi-window | **Siklus hidup UIScene selesai** (wajib sejak iOS 27 SDK, tanpa itu launch gagal): `UIApplicationSceneManifest` di `apple/ios/Info.plist` menunjuk kelas `DucadWindowSceneDelegate` (`apple_ios.rs`), yang menempelkan `UIWindow` winit ke `UIWindowScene` (`attach_window_to_scene` dari `init_mobile`). Dijaga tes `ducad-app/tests/ios_scene_manifest.rs`. Multi-window Stage Manager tetap ditunda (`UIApplicationSupportsMultipleScenes = false`). |
| Aksesibilitas | VoiceOver / TalkBack | **Ditunda** — AccessKit belum punya adapter iOS/Android. |
| Sign in with Apple in-app | `ASAuthorizationController` | Tetap lewat Safari + polling (`ducad-cloud`). |
| Agent Bridge / CLI agent | — | Tidak ada di tablet (soket Unix, proses anak). Chat jaringan & memori tertaut tetap jalan. |

## Jalur data

| | Desktop | iPadOS | Android |
|---|---|---|---|
| `data_dir` (riwayat, preferensi, autosave) | `$HOME/.ducad` | `Library/Application Support/DUCAD` (diteruskan ke crate lain lewat `DUCAD_DATA_DIR`) | `<internal files>/.ducad` (`HOME` di-set `android_main`) |
| `documents_dir` | `$HOME/Documents` | Documents (Files.app "Di iPad Ini ▸ DUCAD") | `Android/data/id.ducad.studio/files` (`DUCAD_DOCUMENTS_DIR`) |

## Verifikasi

- Desktop: `cargo test -p ducad-app -- mobile:: platform::`, `cargo clippy --workspace --all-targets -- -D warnings`.
- iPad: `./build_ipad.sh check` (type-check), lalu ceklis B6 di
  `docs/CEKLIS_UJI_GUI.md` di perangkat/simulator.
- Android: `make android-check`, lalu ceklis B7.

Belum diuji di perangkat nyata oleh agent (tidak ada akses perangkat/Xcode GUI);
ceklis B6/B7 adalah langkah berikutnya.
