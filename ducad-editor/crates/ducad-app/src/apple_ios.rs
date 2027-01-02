//! Integrasi iPadOS lewat UIKit (`objc2`), dipanggil hanya dari thread utama.
//!
//! Semua yang tidak diberikan winit/eframe di iOS tetapi dibutuhkan
//! aplikasi CAD di tablet:
//!
//! - **Peringatan memori** (`UIApplicationDidReceiveMemoryWarning`) →
//!   [`crate::platform::signal_memory_warning`]; eframe sendiri membuang
//!   `Event::MemoryWarning` winit.
//! - **Files.app**: `UIDocumentPickerViewController` untuk membuka berkas
//!   dari iCloud Drive/penyedia lain, `scene:openURLContexts:` untuk berkas
//!   yang dibuka dari aplikasi lain ("Buka di DUCAD"), dan
//!   `UIActivityViewController` (share sheet) untuk hasil ekspor.
//! - **Apple Pencil**: ketuk ganda (`UIPencilInteraction`) dan hover
//!   sebelum menyentuh (`UIHoverGestureRecognizer`, Pencil 2/Pro).
//! - **Haptik** ringan saat tool berganti lewat Pencil.
//! - **Siklus hidup UIScene** (wajib untuk app yang dibangun dengan iOS 27
//!   SDK; tanpa itu UIKit menolak launch: "UIScene life cycle is required").
//!   winit 0.30 masih memakai siklus hidup `UIApplicationDelegate` lama dan
//!   membuat `UIWindow` tanpa `windowScene`, padahal jendela tanpa scene
//!   tidak pernah tampil. Kita mendaftarkan [`SceneDelegate`] (dirujuk
//!   `UISceneDelegateClassName` di `apple/ios/Info.plist`) dan menempelkan
//!   jendela winit ke `UIWindowScene` yang terhubung — pola yang sama
//!   dipakai Slint (`slint-ui/slint#13433`).
//!
//! Objek ObjC yang harus tetap hidup (delegate, recognizer) disimpan di
//! `thread_local` thread utama; `Retained<MainThreadOnly>` tidak `Send`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, ProtocolObject, Sel};
use objc2::{
    define_class, msg_send, sel, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSError, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSProcessInfo,
    NSProcessInfoPowerStateDidChangeNotification, NSProcessInfoThermalStateDidChangeNotification,
    NSSet, NSString, NSURL, NSValue,
};
use objc2_ui_kit::{
    UIActivityViewController, UIApplication, UIApplicationDidEnterBackgroundNotification,
    UIApplicationDidReceiveMemoryWarningNotification, UIApplicationWillEnterForegroundNotification,
    UICoordinateSpace, UIDocumentPickerDelegate, UIDocumentPickerViewController,
    UIDropInteraction, UIDropInteractionDelegate, UIDropOperation, UIDropProposal, UIDropSession,
    UIDragDropSession, UIGestureRecognizerState, UIHoverGestureRecognizer, UIKeyCommand, UIKeyInputEscape,
    UIKeyModifierFlags, UIKeyboardFrameEndUserInfoKey,
    UIKeyboardWillChangeFrameNotification, UIOpenURLContext, UIPencilInteraction,
    UIPencilInteractionDelegate, UIPencilInteractionPhase, UIPencilInteractionSqueeze,
    UIDevice, UIUserInterfaceIdiom, UIScene, UISceneConnectionOptions, UISceneDelegate,
    UISceneSession, UISelectionFeedbackGenerator, UIView, UIViewController, UIWindow,
    UIWindowScene, UIWindowSceneDelegate,
};
use objc2_uniform_type_identifiers::UTType;

use crate::mobile::PencilEvent;

type Observer = Retained<ProtocolObject<dyn NSObjectProtocol>>;

thread_local! {
    static OBSERVERS: RefCell<Vec<Observer>> = const { RefCell::new(Vec::new()) };
    static ACTIVE_PICKER: RefCell<Option<(Retained<UIDocumentPickerViewController>, Retained<PickerDelegate>)>> =
        const { RefCell::new(None) };
    static PENCIL: RefCell<Option<PencilHandles>> = const { RefCell::new(None) };
    static ROOT_VIEW: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
}

/// Inset safe area view winit (poin UIKit). Nol bila view belum terdaftar
/// (dipanggil sebelum `install_pencil_bridge`) atau bukan di thread utama.
pub fn safe_area() -> egui::epaint::MarginF32 {
    if MainThreadMarker::new().is_none() {
        return Default::default();
    }
    ROOT_VIEW.with(|v| {
        v.borrow()
            .as_ref()
            .map(|view| {
                let i = view.safeAreaInsets();
                egui::epaint::MarginF32 {
                    left: i.left as f32,
                    right: i.right as f32,
                    top: i.top as f32,
                    bottom: i.bottom as f32,
                }
            })
            .unwrap_or_default()
    })
}

/// Amati keyboard sistem supaya chrome naik di atasnya. Keyboard mengambang
/// iPad (lebih sempit dari jendela) tidak menggeser apa pun.
pub fn install_keyboard_observer() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let block = block2::RcBlock::new(|note: NonNull<NSNotification>| {
        // SAFETY: UIKit memberi notifikasi yang hidup selama block berjalan.
        let note = unsafe { note.as_ref() };
        // SAFETY: konstanta UIKit yang valid.
        let key = unsafe { UIKeyboardFrameEndUserInfoKey };
        let frame = note
            .userInfo()
            .and_then(|info| info.objectForKey(key))
            .and_then(|v| v.downcast::<NSValue>().ok())
            // SAFETY: nilai kunci ini didokumentasikan sebagai `CGRect`.
            .map(|v| unsafe { v.rectValue() });
        let Some(frame) = frame else {
            return;
        };
        ROOT_VIEW.with(|v| {
            let view = v.borrow();
            let Some(view) = view.as_ref() else {
                return;
            };
            let frame = view.convertRect_fromView(frame, None);
            let bounds = view.bounds();
            let docked = frame.size.width >= bounds.size.width * 0.9;
            let covered = bounds.size.height - frame.origin.y;
            crate::platform::set_keyboard_inset(if docked { covered as f32 } else { 0.0 });
        });
        request_repaint();
    });
    // SAFETY: nama notifikasi adalah konstanta UIKit yang valid; block hidup
    // selama observer disimpan di `OBSERVERS`.
    let token = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(UIKeyboardWillChangeFrameNotification),
            None,
            None,
            &block,
        )
    };
    OBSERVERS.with(|o| o.borrow_mut().push(token));
}

/// Minta frame egui baru dari callback UIKit.
fn request_repaint() {
    PENCIL.with(|p| {
        if let Some(handles) = p.borrow().as_ref() {
            handles.bridge.ivars().ctx.request_repaint();
        }
    });
}

struct PencilHandles {
    bridge: Retained<PencilBridge>,
    _interaction: Retained<UIPencilInteraction>,
    _hover: Retained<UIHoverGestureRecognizer>,
}

// ---------------------------------------------------------------------------
// Peringatan memori
// ---------------------------------------------------------------------------

/// Daftarkan observer peringatan memori. Aman dipanggil berkali-kali
/// (observer tambahan hanya menyalakan flag yang sama).
pub fn install_memory_warning_observer() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let center = NSNotificationCenter::defaultCenter();
    let block = block2::RcBlock::new(|_: NonNull<NSNotification>| {
        crate::platform::signal_memory_warning();
    });
    // SAFETY: nama notifikasi adalah konstanta UIKit yang valid; block hidup
    // selama observer disimpan di `OBSERVERS`.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(UIApplicationDidReceiveMemoryWarningNotification),
            None,
            None,
            &block,
        )
    };
    OBSERVERS.with(|o| o.borrow_mut().push(token));
}

// ---------------------------------------------------------------------------
// Suhu, daya, dan latar belakang
// ---------------------------------------------------------------------------

/// Amati `name` seumur hidup aplikasi; `f` berjalan di thread utama.
fn observe(name: &objc2_foundation::NSNotificationName, f: impl Fn() + 'static) {
    let block = block2::RcBlock::new(move |_: NonNull<NSNotification>| {
        f();
        request_repaint();
    });
    let queue = objc2_foundation::NSOperationQueue::mainQueue();
    // SAFETY: block dijadwalkan di antrean utama, thread yang sama dengan
    // pembuatnya, dan hidup selama observer disimpan di `OBSERVERS`.
    let token = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&queue),
            &block,
        )
    };
    OBSERVERS.with(|o| o.borrow_mut().push(token));
}

fn read_power_state() {
    let info = NSProcessInfo::processInfo();
    let thermal = u8::try_from(info.thermalState().0).unwrap_or(0);
    crate::platform::set_power_state(thermal, info.isLowPowerModeEnabled());
}

pub fn install_power_observers() {
    if MainThreadMarker::new().is_none() {
        return;
    }
    read_power_state();
    // SAFETY: konstanta nama notifikasi Foundation dan UIKit yang valid.
    let (thermal, power, background, foreground) = unsafe {
        (
            NSProcessInfoThermalStateDidChangeNotification,
            NSProcessInfoPowerStateDidChangeNotification,
            UIApplicationDidEnterBackgroundNotification,
            UIApplicationWillEnterForegroundNotification,
        )
    };
    observe(thermal, read_power_state);
    observe(power, read_power_state);
    observe(background, || crate::platform::set_in_background(true));
    observe(foreground, || crate::platform::set_in_background(false));
}

// ---------------------------------------------------------------------------
// Files.app: picker & share sheet
// ---------------------------------------------------------------------------

struct PickerIvars {
    tx: Sender<Option<PathBuf>>,
    /// URL menunjuk berkas asli (bukan salinan sandbox).
    in_place: bool,
}

/// Jalur yang aman dipakai setelah akses security-scoped berakhir: berkas di
/// folder Dokumen DUCAD dipakai langsung, selain itu disalin ke sana.
fn import_url(url: &NSURL) -> Option<PathBuf> {
    let path = PathBuf::from(url.path()?.to_string());
    // SAFETY: pasangan start/stop pada URL yang sama; `start` mengembalikan
    // `false` untuk URL di dalam sandbox, yang tidak perlu dihentikan.
    let scoped = unsafe { url.startAccessingSecurityScopedResource() };
    let adopted =
        crate::save_flow::adopt_into_documents(&path, &crate::platform::documents_dir());
    if scoped {
        unsafe { url.stopAccessingSecurityScopedResource() };
    }
    if adopted.as_ref().is_ok_and(|copy| *copy != path) {
        crate::platform::note_file_copied();
    }
    adopted
        .map_err(|e| log::error!("gagal menyalin {}: {e}", path.display()))
        .ok()
}

/// Antrikan berkas dari `scene:openURLContexts:` untuk dibuka frame berikutnya.
fn queue_url_contexts(contexts: &NSSet<UIOpenURLContext>) {
    for context in contexts.iter() {
        let url = context.URL();
        if url.isFileURL() {
            if let Some(path) = import_url(&url) {
                crate::platform::push_incoming_file(path);
            }
        }
    }
    request_repaint();
}

define_class!(
    // SAFETY: NSObject tidak punya syarat subclass; tidak mengimplementasikan Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DucadDocumentPickerDelegate"]
    #[ivars = PickerIvars]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _controller: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let path = urls.firstObject().and_then(|url| {
                if self.ivars().in_place {
                    import_url(&url)
                } else {
                    url.path().map(|p| PathBuf::from(p.to_string()))
                }
            });
            let _ = self.ivars().tx.send(path);
            finish_picker();
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _controller: &UIDocumentPickerViewController) {
            let _ = self.ivars().tx.send(None);
            finish_picker();
        }
    }
);

impl PickerDelegate {
    fn new(mtm: MainThreadMarker, in_place: bool, tx: Sender<Option<PathBuf>>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PickerIvars { tx, in_place });
        // SAFETY: init NSObject standar.
        unsafe { msg_send![super(this), init] }
    }
}

fn finish_picker() {
    ACTIVE_PICKER.with(|p| *p.borrow_mut() = None);
}

#[allow(deprecated)] // `windows`: cadangan bila belum ada scene yang terhubung.
fn root_view_controller(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    if let Some(key) = connected_window_scene(mtm).and_then(|scene| scene.keyWindow()) {
        return key.rootViewController();
    }
    let app = UIApplication::sharedApplication(mtm);
    let windows = app.windows();
    let key = windows
        .iter()
        .find(|w| w.isKeyWindow())
        .or_else(|| windows.firstObject())?;
    key.rootViewController()
}

// ---------------------------------------------------------------------------
// Siklus hidup UIScene
// ---------------------------------------------------------------------------

/// Nama kelas ObjC delegate scene; HARUS sama dengan nilai
/// `UISceneDelegateClassName` di `apple/ios/Info.plist` (dijaga tes `ios_scene_manifest`).
pub const SCENE_DELEGATE_CLASS_NAME: &str = "DucadWindowSceneDelegate";

/// Jendela terkecil di Stage Manager: seukuran tata letak ringkas iPhone.
const MIN_SCENE_SIZE: CGSize = CGSize { width: 360.0, height: 500.0 };

define_class!(
    // SAFETY: NSObject tidak punya syarat subclass; tidak mengimplementasikan Drop.
    // UIKit sendiri yang meng-alloc/init kelas ini (`[[Cls alloc] init]`) saat
    // scene pertama terhubung, jadi tidak boleh punya ivar yang butuh inisialisasi.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DucadWindowSceneDelegate"]
    struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}

    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn will_connect(
            &self,
            scene: &UIScene,
            _session: &UISceneSession,
            options: &UISceneConnectionOptions,
        ) {
            // Header UIKit menandai `URLContexts` nonnull, tetapi iPhone
            // (iOS 27.2) mengembalikan nil saat dibuka tanpa berkas. Binding
            // `options.URLContexts()` panik pada nil, dan panik di dalam
            // callback ObjC berakhir `abort()` — jadi ambil sebagai Option.
            // SAFETY: selector valid; tipe kembalian `NSSet<UIOpenURLContext> *`.
            let contexts: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { msg_send![options, URLContexts] };
            if let Some(contexts) = contexts {
                queue_url_contexts(&contexts);
            }
            let Some(window_scene) = scene.downcast_ref::<UIWindowScene>() else {
                return;
            };
            if let Some(limits) = window_scene.sizeRestrictions() {
                limits.setMinimumSize(MIN_SCENE_SIZE);
            }
            // Jendela yang sudah dibuat winit sebelum scene terhubung (bila
            // ada) ditempelkan di sini; yang dibuat sesudahnya lewat
            // `attach_window_to_scene`. Jendela tersembunyi dibiarkan —
            // menempelkannya akan memaksanya tampil.
            #[allow(deprecated)]
            let windows = UIApplication::sharedApplication(self.mtm()).windows();
            for window in windows.iter() {
                if !window.isHidden() {
                    attach(&window, window_scene);
                }
            }
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open_urls(&self, _scene: &UIScene, contexts: &NSSet<UIOpenURLContext>) {
            queue_url_contexts(contexts);
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

/// Daftarkan kelas [`SceneDelegate`] ke runtime ObjC. `define_class!`
/// mendaftar malas pada akses pertama, sedangkan UIKit mencari kelas lewat
/// `NSClassFromString` saat scene terhubung — jadi panggil ini sebelum
/// `UIApplicationMain` (yakni sebelum `eframe::run_native`).
pub fn register_scene_delegate() {
    let _ = SceneDelegate::class();
}

/// `UIWindowScene` pertama yang sudah terhubung, bila ada.
fn connected_window_scene(mtm: MainThreadMarker) -> Option<Retained<UIWindowScene>> {
    UIApplication::sharedApplication(mtm)
        .connectedScenes()
        .iter()
        .find_map(|scene| scene.downcast::<UIWindowScene>().ok())
}

/// Tempelkan `window` ke `scene` dan tampilkan. winit sudah memanggil
/// `makeKeyAndVisible`, tetapi jendela tanpa scene tidak pernah sampai ke
/// layar, jadi diulang setelah scene terpasang. Frame diselaraskan dengan
/// bounds scene (bisa lebih kecil dari layar saat Split View/Stage Manager).
#[allow(deprecated)] // `coordinateSpace`: penggantinya `effectiveGeometry` baru ada di iOS 26.
fn attach(window: &UIWindow, scene: &UIWindowScene) {
    if window.windowScene().as_deref() == Some(scene) {
        return;
    }
    window.setWindowScene(Some(scene));
    window.setFrame(scene.coordinateSpace().bounds());
    window.makeKeyAndVisible();
}

/// Tempelkan jendela winit milik `cc` ke scene yang terhubung. Dipanggil
/// dari `DuCADApp::init_mobile` — eframe membuat jendela saat
/// `Event::Resumed` (`applicationDidBecomeActive`), yang terjadi SETELAH
/// `scene:willConnectToSession:`, sehingga jalur delegate saja tidak cukup.
/// Mengembalikan `false` bila belum ada scene atau handle jendela tak tersedia.
pub fn attach_window_to_scene(cc: &eframe::CreationContext<'_>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(view) = ui_view_from(cc) else {
        return false;
    };
    let Some(window) = view.window() else {
        return false;
    };
    let Some(scene) = connected_window_scene(mtm) else {
        return false;
    };
    attach(&window, &scene);
    true
}

/// Tampilkan picker Files.app untuk ekstensi yang diberikan. Hasil (atau
/// `None` saat dibatalkan) dikirim lewat `tx`. Impor memakai salinan sandbox
/// (`asCopy`); `in_place` menerima URL asli dan melewatkannya ke [`import_url`].
/// Mengembalikan `false` bila picker tidak bisa ditampilkan.
pub fn present_document_picker(extensions: &[&str], in_place: bool, tx: Sender<Option<PathBuf>>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let types: Vec<Retained<UTType>> = extensions
        .iter()
        .filter_map(|ext| UTType::typeWithFilenameExtension(&NSString::from_str(ext)))
        .collect();
    if types.is_empty() {
        return false;
    }
    let Some(root) = root_view_controller(mtm) else {
        return false;
    };
    let content_types = NSArray::from_retained_slice(&types);
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        UIDocumentPickerViewController::alloc(mtm),
        &content_types,
        !in_place,
    );
    let delegate = PickerDelegate::new(mtm, in_place, tx);
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    root.presentViewController_animated_completion(&picker, true, None);
    ACTIVE_PICKER.with(|p| *p.borrow_mut() = Some((picker, delegate)));
    true
}

/// Share sheet untuk satu berkas (hasil ekspor). `anchor` adalah rect
/// (poin egui) tombol pemicu: di iPad share sheet wajib popover.
pub fn share_file(path: &Path, anchor: Option<egui::Rect>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(path_str) = path.to_str() else {
        return false;
    };
    let Some(root) = root_view_controller(mtm) else {
        return false;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path_str));
    let items = NSArray::from_slice(&[&*url as &objc2::runtime::AnyObject]);
    // SAFETY: activity items adalah NSURL berkas yang ada.
    let vc = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(mtm),
            &items,
            None,
        )
    };
    if let (Some(pop), Some(view)) = (vc.popoverPresentationController(), root.view()) {
        pop.setSourceView(Some(&view));
        let rect = match anchor {
            Some(r) => CGRect::new(
                CGPoint::new(f64::from(r.min.x), f64::from(r.min.y)),
                CGSize::new(f64::from(r.width()), f64::from(r.height())),
            ),
            None => {
                let b = view.bounds();
                CGRect::new(
                    CGPoint::new(b.size.width / 2.0, b.size.height - 1.0),
                    CGSize::new(1.0, 1.0),
                )
            }
        };
        pop.setSourceRect(rect);
    }
    root.presentViewController_animated_completion(&vc, true, None);
    true
}

// ---------------------------------------------------------------------------
// Apple Pencil: ketuk ganda + hover
// ---------------------------------------------------------------------------

struct BridgeIvars {
    tx: Sender<PencilEvent>,
    ctx: egui::Context,
    view: Retained<UIView>,
}

define_class!(
    // SAFETY: NSObject tidak punya syarat subclass; tidak mengimplementasikan Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DucadPencilBridge"]
    #[ivars = BridgeIvars]
    struct PencilBridge;

    unsafe impl NSObjectProtocol for PencilBridge {}

    impl PencilBridge {
        #[unsafe(method(onHover:))]
        fn on_hover(&self, recognizer: &UIHoverGestureRecognizer) {
            let ivars = self.ivars();
            let state = recognizer.state();
            let event = if state == UIGestureRecognizerState::Ended
                || state == UIGestureRecognizerState::Cancelled
                || state == UIGestureRecognizerState::Failed
            {
                PencilEvent::HoverEnded
            } else {
                let p = recognizer.locationInView(Some(&ivars.view));
                PencilEvent::Hover(egui::pos2(p.x as f32, p.y as f32))
            };
            let _ = ivars.tx.send(event);
            ivars.ctx.request_repaint();
        }
    }

    #[allow(deprecated)] // `pencilInteractionDidTap:` masih dipanggil iPadOS 12–18.
    unsafe impl UIPencilInteractionDelegate for PencilBridge {
        #[unsafe(method(pencilInteractionDidTap:))]
        fn did_tap(&self, _interaction: &UIPencilInteraction) {
            let ivars = self.ivars();
            let _ = ivars.tx.send(PencilEvent::DoubleTap);
            ivars.ctx.request_repaint();
        }

        #[unsafe(method(pencilInteraction:didReceiveSqueeze:))]
        fn did_squeeze(
            &self,
            _interaction: &UIPencilInteraction,
            squeeze: &UIPencilInteractionSqueeze,
        ) {
            if squeeze.phase() == UIPencilInteractionPhase::Ended {
                let ivars = self.ivars();
                let _ = ivars.tx.send(PencilEvent::Squeeze);
                ivars.ctx.request_repaint();
            }
        }
    }
);

impl PencilBridge {
    fn new(
        mtm: MainThreadMarker,
        tx: Sender<PencilEvent>,
        ctx: egui::Context,
        view: Retained<UIView>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(BridgeIvars { tx, ctx, view });
        // SAFETY: init NSObject standar.
        unsafe { msg_send![super(this), init] }
    }
}

/// `UIView` winit dari handle jendela eframe.
fn ui_view_from(cc: &eframe::CreationContext<'_>) -> Option<Retained<UIView>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = cc.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::UiKit(h) => {
            let ptr = h.ui_view.as_ptr().cast::<UIView>();
            // SAFETY: winit menjamin pointer ini `UIView` yang hidup selama
            // jendela ada; kita me-retain supaya aman disimpan.
            Some(unsafe { &*ptr }.retain())
        }
        _ => None,
    }
}

/// Pasang `UIPencilInteraction` + `UIHoverGestureRecognizer` pada view
/// winit. Event dikirim lewat `tx`; `ctx.request_repaint()` dipanggil
/// supaya frame egui berjalan walau tidak ada sentuhan.
pub fn install_pencil_bridge(
    cc: &eframe::CreationContext<'_>,
    ctx: egui::Context,
    tx: Sender<PencilEvent>,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(view) = ui_view_from(cc) else {
        return false;
    };
    ROOT_VIEW.with(|v| *v.borrow_mut() = Some(view.clone()));
    let bridge = PencilBridge::new(mtm, tx, ctx, view.clone());

    let interaction = UIPencilInteraction::new(mtm);
    interaction.setDelegate(Some(ProtocolObject::from_ref(&*bridge)));
    view.addInteraction(ProtocolObject::from_ref(&*interaction));

    // SAFETY: target `bridge` hidup selama disimpan di `PENCIL`; selector
    // `onHover:` didefinisikan di `PencilBridge`.
    let hover = unsafe {
        UIHoverGestureRecognizer::initWithTarget_action(
            UIHoverGestureRecognizer::alloc(mtm),
            Some(&bridge),
            Some(sel!(onHover:)),
        )
    };
    // Recognizer ini hanya MENGAMATI hover. Default UIKit-nya
    // (`cancelsTouchesInView`/`delaysTouchesEnded` = YES) membatalkan
    // sentuhan Pencil yang mendarat saat hover masih dikenali: ketukan
    // singkat sampai ke egui sebagai `Cancelled` (tanpa "lepas"), sehingga
    // tombol sidebar baru bereaksi bila Pencil ditahan. Matikan semuanya
    // supaya ketukan Pencil sama responsifnya dengan jari.
    hover.setCancelsTouchesInView(false);
    hover.setDelaysTouchesBegan(false);
    hover.setDelaysTouchesEnded(false);
    view.addGestureRecognizer(&hover);

    PENCIL.with(|p| {
        *p.borrow_mut() = Some(PencilHandles {
            bridge,
            _interaction: interaction,
            _hover: hover,
        })
    });
    true
}

// ---------------------------------------------------------------------------
// Keyboard fisik dan seret-lepas berkas
// ---------------------------------------------------------------------------

/// Konteks egui untuk callback yang tidak berjalan di thread utama.
static EGUI: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

/// Nama tombol menurut UIKit: huruf kecil, atau konstanta untuk tombol khusus.
fn uikit_input(key: egui::Key) -> Retained<NSString> {
    if key == egui::Key::Escape {
        // SAFETY: konstanta UIKit yang valid.
        return unsafe { UIKeyInputEscape }.retain();
    }
    NSString::from_str(&key.symbol_or_name().to_lowercase())
}

fn uikit_modifiers(m: egui::Modifiers) -> UIKeyModifierFlags {
    let mut flags = UIKeyModifierFlags::empty();
    flags.set(UIKeyModifierFlags::Command, m.command);
    flags.set(UIKeyModifierFlags::Shift, m.shift);
    flags.set(UIKeyModifierFlags::Alternate, m.alt);
    flags
}

/// Implementasi `-[WinitViewController ducadKeyCommand:]`.
extern "C-unwind" fn key_command_imp(_this: *mut AnyObject, _cmd: Sel, sender: *mut UIKeyCommand) {
    // SAFETY: UIKit mengirim `UIKeyCommand` yang kita daftarkan dan hidup
    // selama pemanggilan ini.
    let Some(sender) = (unsafe { sender.as_ref() }) else {
        return;
    };
    let (input, flags) = (sender.input(), sender.modifierFlags());
    let hit = crate::key_commands::key_commands().into_iter().find(|c| {
        uikit_modifiers(c.modifiers) == flags && input.as_ref() == Some(&uikit_input(c.key))
    });
    if let Some(c) = hit {
        crate::key_commands::press(c.key, c.modifiers);
        request_repaint();
    }
}

/// Daftarkan `key_commands()` pada view controller winit. Saat kotak teks
/// fokus, UIKit mendahulukan pengetikan untuk pintasan tanpa ⌘.
pub fn install_key_commands(cc: &eframe::CreationContext<'_>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(controller) = ui_view_from(cc).and_then(|v| v.window()?.rootViewController()) else {
        return;
    };
    let cls: *const AnyClass = controller.class();
    let imp: extern "C-unwind" fn(*mut AnyObject, Sel, *mut UIKeyCommand) = key_command_imp;
    // SAFETY: kelas view controller winit hidup selama proses; tanda tangan
    // IMP `(id self, SEL _cmd, id sender) -> void` cocok dengan "v@:@".
    unsafe {
        let imp: Imp = std::mem::transmute(imp);
        objc2::ffi::class_addMethod(cls.cast_mut(), sel!(ducadKeyCommand:), imp, c"v@:@".as_ptr());
    }
    for c in crate::key_commands::key_commands() {
        // SAFETY: selector `ducadKeyCommand:` baru saja ditambahkan.
        let command = unsafe {
            UIKeyCommand::keyCommandWithInput_modifierFlags_action(
                &uikit_input(c.key),
                uikit_modifiers(c.modifiers),
                sel!(ducadKeyCommand:),
                mtm,
            )
        };
        command.setDiscoverabilityTitle(Some(&NSString::from_str(&c.title)));
        controller.addKeyCommand(&command);
    }
}

define_class!(
    // SAFETY: NSObject tidak punya syarat subclass; tidak mengimplementasikan Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DucadDropDelegate"]
    struct DropDelegate;

    unsafe impl NSObjectProtocol for DropDelegate {}

    unsafe impl UIDropInteractionDelegate for DropDelegate {
        #[unsafe(method(dropInteraction:canHandleSession:))]
        fn can_handle(
            &self,
            _interaction: &UIDropInteraction,
            session: &ProtocolObject<dyn UIDropSession>,
        ) -> bool {
            let data = NSArray::from_retained_slice(&[NSString::from_str("public.data")]);
            session.hasItemsConformingToTypeIdentifiers(&data)
        }

        #[unsafe(method_id(dropInteraction:sessionDidUpdate:))]
        fn did_update(
            &self,
            _interaction: &UIDropInteraction,
            _session: &ProtocolObject<dyn UIDropSession>,
        ) -> Retained<UIDropProposal> {
            UIDropProposal::initWithDropOperation(
                UIDropProposal::alloc(self.mtm()),
                UIDropOperation::Copy,
            )
        }

        #[unsafe(method(dropInteraction:performDrop:))]
        fn perform_drop(
            &self,
            _interaction: &UIDropInteraction,
            session: &ProtocolObject<dyn UIDropSession>,
        ) {
            for item in session.items().iter() {
                let provider = item.itemProvider();
                let Some(kind) = provider.registeredTypeIdentifiers().firstObject() else {
                    continue;
                };
                let done = block2::RcBlock::new(|url: *mut NSURL, error: *mut NSError| {
                    // SAFETY: berkas sementara di `url` ada selama block ini
                    // berjalan, jadi disalin sebelum kembali.
                    match unsafe { url.as_ref() } {
                        Some(url) => {
                            if let Some(path) = import_url(url) {
                                crate::platform::push_incoming_file(path);
                            }
                        }
                        None => log::error!(
                            "berkas yang dijatuhkan gagal dimuat: {:?}",
                            unsafe { error.as_ref() }
                        ),
                    }
                    if let Some(ctx) = EGUI.get() {
                        ctx.request_repaint();
                    }
                });
                // SAFETY: block tidak menangkap apa pun, jadi aman dijalankan
                // di thread mana pun.
                unsafe {
                    provider.loadFileRepresentationForTypeIdentifier_completionHandler(&kind, &done);
                }
            }
        }
    }
);

thread_local! {
    static DROP_DELEGATE: RefCell<Option<Retained<DropDelegate>>> = const { RefCell::new(None) };
}

/// Terima berkas yang diseret dari Files atau aplikasi lain.
pub fn install_drop_target(cc: &eframe::CreationContext<'_>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(view) = ui_view_from(cc) else {
        return;
    };
    let _ = EGUI.set(cc.egui_ctx.clone());
    let delegate = DropDelegate::alloc(mtm).set_ivars(());
    // SAFETY: init NSObject standar.
    let delegate: Retained<DropDelegate> = unsafe { msg_send![super(delegate), init] };
    let interaction = UIDropInteraction::initWithDelegate(
        UIDropInteraction::alloc(mtm),
        ProtocolObject::from_ref(&*delegate),
    );
    view.addInteraction(ProtocolObject::from_ref(&*interaction));
    DROP_DELEGATE.with(|d| *d.borrow_mut() = Some(delegate));
}

// ---------------------------------------------------------------------------
// Keyboard: keypad ringkas egui menggantikan keyboard sistem
// ---------------------------------------------------------------------------

/// `true` = pengguna memilih keyboard sistem untuk kotak teks yang fokus.
static SYSTEM_KEYBOARD: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// `inputView` kosong (tinggi 0): view winit tetap first responder
    /// (keyboard fisik & `insertText:` tetap jalan) tanpa keyboard di layar.
    static EMPTY_INPUT_VIEW: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
}

/// Implementasi `-[WinitView inputView]`. UIKit memanggilnya di thread
/// utama; nilai kembali +0 (view dipegang `EMPTY_INPUT_VIEW`).
extern "C-unwind" fn input_view_imp(_this: *mut AnyObject, _cmd: Sel) -> *mut AnyObject {
    if SYSTEM_KEYBOARD.load(Ordering::Relaxed) {
        return std::ptr::null_mut();
    }
    EMPTY_INPUT_VIEW.with(|v| {
        v.borrow()
            .as_ref()
            .map_or(std::ptr::null_mut(), |view| Retained::as_ptr(view).cast_mut().cast())
    })
}

/// Sembunyikan keyboard sistem iPad agar keypad ringkas egui
/// (`ducad_ui::CompactKeyboard`) yang dipakai. winit 0.30 tidak memberi
/// kendali `inputView`, jadi metode itu ditambahkan ke kelas view winit
/// saat runtime. Mengembalikan `false` bila gagal (keyboard sistem tetap
/// dipakai seperti sebelumnya).
pub fn install_compact_keyboard(cc: &eframe::CreationContext<'_>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(view) = ui_view_from(cc) else {
        return false;
    };
    let empty = UIView::initWithFrame(UIView::alloc(mtm), CGRect::ZERO);
    EMPTY_INPUT_VIEW.with(|v| *v.borrow_mut() = Some(empty));

    let cls: *const AnyClass = view.class();
    let imp: extern "C-unwind" fn(*mut AnyObject, Sel) -> *mut AnyObject = input_view_imp;
    // SAFETY: `cls` kelas view winit yang hidup selama proses; tanda tangan
    // IMP (`id self, SEL _cmd) -> id`) cocok dengan encoding "@@:".
    // `class_replaceMethod` menambah metode bila kelas belum punya sendiri
    // (WinitView mewarisi `inputView` dari UIResponder).
    unsafe {
        let imp: Imp = std::mem::transmute(imp);
        objc2::ffi::class_replaceMethod(cls.cast_mut(), sel!(inputView), imp, c"@@:".as_ptr());
    }

    // Bilah pintasan iPad (undo/redo/tempel) ikut tampil walau keyboard
    // disembunyikan; kosongkan supaya tidak ada sisa bilah di bawah layar.
    let item = view.inputAssistantItem();
    let none = NSArray::<AnyObject>::new();
    // SAFETY: setter properti `UITextInputAssistantItem` dengan array kosong.
    unsafe {
        let _: () = msg_send![&*item, setLeadingBarButtonGroups: &*none];
        let _: () = msg_send![&*item, setTrailingBarButtonGroups: &*none];
    }
    true
}

/// Beralih antara keyboard sistem (`true`) dan keypad ringkas (`false`).
/// `reloadInputViews` membuat UIKit membaca ulang `inputView` saat view
/// sudah menjadi first responder.
pub fn set_system_keyboard(on: bool) {
    if SYSTEM_KEYBOARD.swap(on, Ordering::Relaxed) == on || MainThreadMarker::new().is_none() {
        return;
    }
    ROOT_VIEW.with(|v| {
        if let Some(view) = v.borrow().as_ref() {
            view.reloadInputViews();
        }
    });
}

/// Aplikasi berjalan di iPhone (bukan iPad).
pub fn is_phone() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| {
        UIDevice::currentDevice(mtm).userInterfaceIdiom() == UIUserInterfaceIdiom::Phone
    })
}

/// Seretan dari tepi bawah iPhone masuk ke kanvas dulu; pindah aplikasi butuh
/// seretan kedua. Indikator home tidak disembunyikan; efek gabungan keduanya
/// belum diuji di perangkat.
pub fn defer_bottom_edge_gesture(cc: &eframe::CreationContext<'_>) {
    use winit::platform::ios::{ScreenEdge, WindowExtIOS};
    if let Some(window) = cc.winit_window() {
        window.set_preferred_screen_edges_deferring_system_gestures(ScreenEdge::BOTTOM);
    }
}

/// Haptik "pilihan berubah" (tool berganti lewat Pencil).
pub fn haptic_selection_changed() {
    if let Some(mtm) = MainThreadMarker::new() {
        UISelectionFeedbackGenerator::new(mtm).selectionChanged();
    }
}
