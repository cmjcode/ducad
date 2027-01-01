//! Abstraksi platform: desktop vs tablet (iPadOS, Android).
//!
//! Semua keputusan "ini tablet" dan semua jalur berkas per-platform
//! dikumpulkan di sini supaya modul lain tidak menebar `cfg(target_os)`
//! sendiri-sendiri. Prinsip:
//!
//! - **Mobile** = iPadOS atau Android: sentuh sebagai input utama, tidak ada
//!   proses anak/soket Unix untuk agent, memori terbatas (aplikasi bisa
//!   dimatikan OS kapan saja), dan GPU hemat daya.
//! - Jalur data di tablet selalu di dalam sandbox aplikasi. Di Android,
//!   `android_main` (crate `ducad-android`) mengeset `HOME` ke folder data
//!   internal sebelum apa pun berjalan, sehingga kode `$HOME/.ducad` yang
//!   sudah ada (riwayat, konfigurasi chat, kunci API) ikut bekerja tanpa
//!   perubahan.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

/// Nama env var yang diisi `ducad-android` dengan folder dokumen yang
/// terlihat pengguna (`getExternalFilesDir`).
pub const DOCUMENTS_DIR_ENV: &str = "DUCAD_DOCUMENTS_DIR";

/// Folder data pengganti `$HOME/.ducad`, dibaca juga oleh `ducad-cloud`,
/// `ducad-chat`, dan `ducad-assist` yang tidak boleh bergantung pada crate ini.
pub const DATA_DIR_ENV: &str = "DUCAD_DATA_DIR";

/// Beri tahu crate lain letak folder data. Di iOS `$HOME` adalah akar
/// kontainer yang tidak bisa ditulis, jadi sesi akun dan pengaturan chat
/// harus diarahkan ke Application Support. Dipanggil sebelum thread dibuat.
pub fn publish_data_dir() {
    if cfg!(target_os = "ios") && std::env::var_os(DATA_DIR_ENV).is_none() {
        std::env::set_var(DATA_DIR_ENV, data_dir());
    }
}

/// Benar bila dikompilasi untuk tablet (iPadOS/Android).
pub const IS_MOBILE: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// Lihat [`IS_MOBILE`]; bentuk fungsi untuk dipakai dalam ekspresi.
pub fn is_mobile() -> bool {
    IS_MOBILE
}

/// Sentuh sebagai input utama: selalu di tablet, atau di desktop bila
/// jendela sempit (uji tata letak tablet lewat mouse/trackpad). Jendela lebar
/// bisa dipaksa dengan `DUCAD_TOUCH=1`, untuk meniru iPad lanskap.
pub fn touch_first(screen_width: f32) -> bool {
    IS_MOBILE || screen_width < 1050.0 || touch_forced()
}

fn touch_forced() -> bool {
    static FORCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| std::env::var("DUCAD_TOUCH").is_ok_and(|v| v == "1"))
}

/// Label boleh menyebut pintasan keyboard.
pub fn key_hints() -> bool {
    (!IS_MOBILE && !touch_forced()) || crate::key_commands::keyboard_seen()
}

/// Nilai bawaan backdrop GPU Liquid Glass. Di tablet dimatikan: blur
/// offscreen tiap frame mahal di GPU hemat daya dan terasa panas/boros
/// baterai; panel memakai isian datar (tetap bisa dinyalakan di ⚙).
pub fn glass_gpu_default() -> bool {
    !IS_MOBILE
}

/// Folder data aplikasi (riwayat, preferensi, autosave).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV) {
        return PathBuf::from(dir);
    }
    #[cfg(target_os = "ios")]
    {
        crate::apple::apple_app_support_directory().join("DUCAD")
    }
    #[cfg(not(target_os = "ios"))]
    {
        match std::env::var_os("HOME") {
            Some(home) => PathBuf::from(home).join(".ducad"),
            None => PathBuf::from(".ducad"),
        }
    }
}

/// Folder dokumen yang terlihat pengguna (Files.app "Di iPad Ini ▸ DUCAD",
/// Android `Android/data/<paket>/files`, desktop `$HOME/Documents`).
pub fn documents_dir() -> PathBuf {
    #[cfg(target_os = "ios")]
    {
        crate::apple::apple_documents_directory()
    }
    #[cfg(not(target_os = "ios"))]
    {
        if let Some(dir) = std::env::var_os(DOCUMENTS_DIR_ENV) {
            return PathBuf::from(dir);
        }
        match std::env::var_os("HOME") {
            Some(home) => PathBuf::from(home).join("Documents"),
            None => PathBuf::from("Documents"),
        }
    }
}

/// Berkas pemulihan: ditulis saat aplikasi ditidurkan OS (tablet) dan
/// berkala, dibaca kembali saat start bila ada.
pub fn autosave_path() -> PathBuf {
    data_dir().join("autosave.ducad")
}

/// Jalur berkas penanda bahwa `autosave.ducad` milik dokumen `path`
/// (supaya pemulihan membuka ulang nama berkas yang benar).
pub fn autosave_origin_path() -> PathBuf {
    data_dir().join("autosave.origin")
}

/// Inset safe area tiruan untuk menguji tata letak di desktop:
/// `atas,kiri,bawah,kanan` dalam poin, mis. `59,0,34,0`.
pub const SAFE_AREA_ENV: &str = "DUCAD_SAFE_AREA";

/// Ukuran jendela awal tiruan di desktop, mis. `393x852` untuk iPhone.
pub const WINDOW_ENV: &str = "DUCAD_WINDOW";

pub fn window_size() -> [f32; 2] {
    std::env::var(WINDOW_ENV).ok().and_then(|v| parse_size(&v)).unwrap_or([1640.0, 900.0])
}

/// `lebar`x`tinggi` → ukuran jendela yang masuk akal.
pub fn parse_size(text: &str) -> Option<[f32; 2]> {
    let (w, h) = text.split_once('x')?;
    let size = [w.trim().parse().ok()?, h.trim().parse().ok()?];
    size.iter().all(|v: &f32| (200.0..=8000.0).contains(v)).then_some(size)
}

/// Inset safe area jendela (poin): notch, sudut membulat, indikator home.
/// Nol di desktop dan Android (di sana winit sudah menyisakan system bar).
pub fn safe_area() -> egui::epaint::MarginF32 {
    #[cfg(target_os = "ios")]
    {
        crate::apple_ios::safe_area()
    }
    #[cfg(not(target_os = "ios"))]
    {
        static FAKE: std::sync::OnceLock<egui::epaint::MarginF32> = std::sync::OnceLock::new();
        *FAKE.get_or_init(|| {
            std::env::var(SAFE_AREA_ENV).ok().and_then(|v| parse_insets(&v)).unwrap_or_default()
        })
    }
}

/// `atas,kiri,bawah,kanan` → inset.
pub fn parse_insets(text: &str) -> Option<egui::epaint::MarginF32> {
    let v: Vec<f32> = text.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let [top, left, bottom, right] = v.try_into().ok()?;
    Some(egui::epaint::MarginF32 { left, right, top, bottom })
}

static KEYBOARD_INSET: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Tinggi keyboard sistem yang menutupi bagian bawah jendela (poin).
pub fn keyboard_inset() -> f32 {
    f32::from_bits(KEYBOARD_INSET.load(Ordering::Relaxed))
}

pub fn set_keyboard_inset(height: f32) {
    KEYBOARD_INSET.store(height.max(0.0).to_bits(), Ordering::Relaxed);
}

static INCOMING_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Dipanggil OS saat pengguna memilih "Buka di DUCAD" di aplikasi lain.
pub fn push_incoming_file(path: PathBuf) {
    INCOMING_FILES.lock().unwrap_or_else(PoisonError::into_inner).push(path);
}

/// Ambil berkas yang menunggu dibuka.
pub fn take_incoming_files() -> Vec<PathBuf> {
    std::mem::take(&mut *INCOMING_FILES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Sentuhan dengan tekanan ini berasal dari stylus. winit iOS melaporkan
/// tekanan untuk setiap sentuhan Pencil (termasuk nilai 0 di awal kontak) dan
/// untuk jari hanya di iPhone ber-3D Touch, yang tidak mendukung Pencil.
/// Di Android jari pun melaporkan tekanan, jadi nilai nol tidak dihitung.
pub fn force_means_pencil(force: Option<f32>) -> bool {
    if cfg!(target_os = "android") {
        force.is_some_and(|f| f > 0.0)
    } else {
        force.is_some() && !is_phone()
    }
}

static PHONE: AtomicBool = AtomicBool::new(false);

/// Perangkat iPhone; ditetapkan sekali saat start.
pub fn is_phone() -> bool {
    PHONE.load(Ordering::Relaxed)
}

pub fn set_phone(on: bool) {
    PHONE.store(on, Ordering::Relaxed);
}

static FILE_COPIED: AtomicBool = AtomicBool::new(false);

/// Berkas dari luar baru saja disalin ke folder Dokumen DUCAD.
pub fn note_file_copied() {
    FILE_COPIED.store(true, Ordering::SeqCst);
}

/// Ambil (dan padamkan) tanda [`note_file_copied`].
pub fn take_file_copied() -> bool {
    FILE_COPIED.swap(false, Ordering::SeqCst)
}

/// Seberapa longgar perangkat untuk kerja berat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PowerHint {
    #[default]
    Normal,
    /// Panas, mode hemat daya, atau memori menipis: kurangi kualitas.
    Constrained,
    /// Sangat panas: hentikan kerja yang tidak diminta langsung.
    Critical,
}

/// 0 = nominal, 1 = fair, 2 = serious, 3 = critical (`NSProcessInfoThermalState`).
static THERMAL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static LOW_POWER: AtomicBool = AtomicBool::new(false);
static LOW_MEMORY: AtomicBool = AtomicBool::new(false);
static IN_BACKGROUND: AtomicBool = AtomicBool::new(false);

pub fn set_power_state(thermal: u8, low_power: bool) {
    THERMAL.store(thermal, Ordering::Relaxed);
    LOW_POWER.store(low_power, Ordering::Relaxed);
}

pub fn power_hint() -> PowerHint {
    power_hint_for(
        THERMAL.load(Ordering::Relaxed),
        LOW_POWER.load(Ordering::Relaxed),
        LOW_MEMORY.load(Ordering::Relaxed),
    )
}

fn power_hint_for(thermal: u8, low_power: bool, low_memory: bool) -> PowerHint {
    match thermal {
        3.. => PowerHint::Critical,
        2 => PowerHint::Constrained,
        _ if low_power || low_memory => PowerHint::Constrained,
        _ => PowerHint::Normal,
    }
}

/// Aplikasi di latar: iOS mematikan proses yang mengirim kerja GPU dari sana.
pub fn in_background() -> bool {
    IN_BACKGROUND.load(Ordering::Relaxed)
}

pub fn set_in_background(background: bool) {
    IN_BACKGROUND.store(background, Ordering::Relaxed);
}

static MEMORY_WARNING: AtomicBool = AtomicBool::new(false);

/// Dipanggil observer OS (iOS `UIApplicationDidReceiveMemoryWarning`) dari
/// thread mana pun; aplikasi membacanya di awal frame berikutnya.
pub fn signal_memory_warning() {
    LOW_MEMORY.store(true, Ordering::Relaxed);
    MEMORY_WARNING.store(true, Ordering::SeqCst);
}

/// Ambil dan reset sinyal peringatan memori.
pub fn take_memory_warning() -> bool {
    MEMORY_WARNING.swap(false, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_and_low_power_reduce_the_budget() {
        use PowerHint::*;
        for (thermal, low_power, low_memory, want) in [
            (0, false, false, Normal),
            (1, false, false, Normal),
            (1, true, false, Constrained),
            (0, false, true, Constrained),
            (2, false, false, Constrained),
            (3, true, false, Critical),
        ] {
            assert_eq!(power_hint_for(thermal, low_power, low_memory), want);
        }
    }

    #[test]
    fn touch_first_follows_width_on_desktop() {
        if !IS_MOBILE {
            assert!(touch_first(800.0));
            assert!(!touch_first(1600.0));
        }
    }

    #[test]
    fn fake_insets_are_parsed_strictly() {
        let m = parse_insets("59, 1, 34, 2").unwrap();
        assert_eq!((m.top, m.left, m.bottom, m.right), (59.0, 1.0, 34.0, 2.0));
        assert!(parse_insets("59,0,34").is_none());
        assert!(parse_insets("a,0,34,0").is_none());
    }

    #[test]
    fn window_size_is_parsed_strictly() {
        assert_eq!(parse_size("393x852"), Some([393.0, 852.0]));
        for bad in ["393", "393x", "axb", "10x10", "NaNx800"] {
            assert_eq!(parse_size(bad), None, "{bad}");
        }
    }

    #[test]
    fn memory_warning_is_edge_triggered() {
        assert!(!take_memory_warning());
        signal_memory_warning();
        assert!(take_memory_warning());
        assert!(!take_memory_warning());
    }

    #[test]
    fn autosave_lives_under_data_dir() {
        assert!(autosave_path().starts_with(data_dir()));
    }
}
