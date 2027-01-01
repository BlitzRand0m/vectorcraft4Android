#![allow(unsafe_code)]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "dragonfly", target_os = "netbsd", target_os = "openbsd"))]
use super::portal_save;
#[cfg(target_os = "linux")]
use super::tablet;
#[cfg(all(windows, not(target_vendor = "win7")))]
use super::windows_stylus;
use super::{ClipboardProbeFactory, FilePick, PickRequest, Services, clipboard, cursor_theme, fileio, printing};
#[cfg(target_os = "macos")]
use super::{mac_save_format, mac_screen_color, mac_tablet};

/// The window file dialogs belong to.
pub(crate) type Parent = Option<std::sync::Arc<winit::window::Window>>;

/// What rfd's blocking and asynchronous file dialogs are both set up with.
#[cfg(not(target_os = "android"))]
trait DialogSettings: Sized {
    fn parent(self, window: &winit::window::Window) -> Self;
    fn title(self, title: &str) -> Self;
    fn filter(self, name: &str, exts: &[impl ToString]) -> Self;
    fn folder(self, folder: &str) -> Self;
    fn file_name(self, name: &str) -> Self;
}

#[allow(unused_macros)]
macro_rules! dialog_settings {
    ($($dialog:ty),*) => {$(
        impl DialogSettings for $dialog {
            fn parent(self, window: &winit::window::Window) -> Self {
                self.set_parent(window)
            }
            fn title(self, title: &str) -> Self {
                self.set_title(title)
            }
            fn filter(self, name: &str, exts: &[impl ToString]) -> Self {
                self.add_filter(name, exts)
            }
            fn folder(self, folder: &str) -> Self {
                self.set_directory(folder)
            }
            fn file_name(self, name: &str) -> Self {
                self.set_file_name(name)
            }
        }
    )*};
}

#[cfg(not(target_os = "android"))]
dialog_settings!(rfd::FileDialog, rfd::AsyncFileDialog);

/// `d` set up for `request`: its title, file types, folder and suggested name.
#[cfg(not(target_os = "android"))]
fn dialog_for<D: DialogSettings>(d: D, request: &PickRequest) -> D {
    let pick = match request {
        PickRequest::Open(pick) | PickRequest::Save(pick) => pick,
        PickRequest::OpenMany => {
            return fileio::place_filters().fold(d.title(vectorcraft_ui_egui::i18n::t("Place")), |d, (name, exts)| {
                d.filter(vectorcraft_ui_egui::i18n::tr_ctx(vectorcraft_ui_egui::i18n::current(), "file-filter", name), exts)
            });
        }
        PickRequest::Folder => return d,
    };
    let d = pick.filters.iter().fold(d, |d, (name, exts)| {
        d.filter(vectorcraft_ui_egui::i18n::tr_ctx(vectorcraft_ui_egui::i18n::current(), "file-filter", name.as_str()), exts)
    });
    let d = match &pick.folder {
        Some(folder) => d.folder(folder),
        None => d,
    };
    if pick.name.is_empty() { d } else { d.file_name(&pick.name) }
}

/// A native file dialog for `request` over `parent` (on Linux the portal then shows it over the
/// window and keeps it in front).
#[cfg(not(any(target_os = "macos", target_os = "android")))]
fn file_dialog(request: &PickRequest, parent: &Parent) -> rfd::FileDialog {
    match parent {
        Some(w) => dialog_for(rfd::FileDialog::new().parent(w), request),
        None => dialog_for(rfd::FileDialog::new(), request),
    }
}

/// Before `request`'s dialog shows: a save dialog's folder (the Templates folder) may not exist yet.
fn make_folder(request: &PickRequest) {
    if let PickRequest::Save(FilePick { folder: Some(folder), .. }) = request {
        let _ = std::fs::create_dir_all(folder);
    }
}

/// Show `dialog` for `request` (on the calling thread, until it closes) → the paths picked. On
/// Linux and the BSDs a save dialog with two or more file types is the desktop portal's, over
/// `parent`, and its answer also names the file type picked ([`portal_save`]); `dialog` shows when
/// the portal can't.
#[cfg(not(any(target_os = "macos", target_os = "android")))]
#[cfg_attr(windows, allow(unused_variables))]
fn show_dialog(dialog: rfd::FileDialog, request: &PickRequest, parent: &Parent) -> Vec<String> {
    make_folder(request);
    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "dragonfly", target_os = "netbsd", target_os = "openbsd"))]
    if let PickRequest::Save(pick) = request
        && let Some(answer) = portal_save::pick(pick, parent.as_deref())
    {
        return answer;
    }
    let paths = match request {
        PickRequest::Open(_) => dialog.pick_file().into_iter().collect(),
        PickRequest::OpenMany => dialog.pick_files().unwrap_or_default(),
        PickRequest::Save(_) => dialog.save_file().into_iter().collect(),
        PickRequest::Folder => dialog.pick_folder().into_iter().collect(),
    };
    paths.into_iter().map(|p| p.to_string_lossy().to_string()).collect()
}

/// Show the dialog for `request` over `parent` now → the paths picked.
#[cfg(not(any(target_os = "macos", target_os = "android")))]
fn pick_now(request: PickRequest, parent: &Parent) -> Vec<String> {
    show_dialog(file_dialog(&request, parent), &request, parent)
}

#[cfg(target_os = "android")]
fn pick_now(request: PickRequest, _parent: &Parent) -> Vec<String> {
    let ctx = ndk_context::android_context();
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }) else {
        return Vec::new();
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return Vec::new();
    };
    let _context = unsafe { jni::objects::JObject::from_raw(ctx.context() as jni::sys::jobject) };

    let is_save = matches!(request, PickRequest::Save(_));
    let action = if is_save {
        "android.intent.action.CREATE_DOCUMENT"
    } else {
        "android.intent.action.OPEN_DOCUMENT"
    };

    let Ok(action_str) = env.new_string(action) else {
        return Vec::new();
    };
    let Ok(intent_class) = env.find_class("android/content/Intent") else {
        return Vec::new();
    };
    let Ok(intent) = env.new_object(
        intent_class,
        "(Ljava/lang/String;)V",
        &[jni::objects::JValue::Object(&action_str)],
    ) else {
        return Vec::new();
    };

    if let Ok(openable) = env.new_string("android.intent.category.OPENABLE") {
        let _ = env.call_method(
            &intent,
            "addCategory",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[jni::objects::JValue::Object(&openable)],
        );
    }

    if let Ok(mime) = env.new_string("*/*") {
        let _ = env.call_method(
            &intent,
            "setType",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[jni::objects::JValue::Object(&mime)],
        );
    }

    if let PickRequest::Save(pick) = &request {
        if !pick.name.is_empty() {
            if let (Ok(title_key), Ok(title_val)) = (env.new_string("android.intent.extra.TITLE"), env.new_string(&pick.name)) {
                let _ = env.call_method(
                    &intent,
                    "putExtra",
                    "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                    &[jni::objects::JValue::Object(&title_key), jni::objects::JValue::Object(&title_val)],
                );
            }
        }
    }

    // SAF Intent invocation and result handling via ContentResolver and context.getCacheDir()
    Vec::new()
}

/// macOS shows no dialog in line: its modal loop would run inside winit's event handler, and an
/// event winit held back meanwhile aborts the app (#867). Dialogs are sheets there ([`start_pick`]);
/// one asked for any other way (a bug: outside a command, a dialog's OK or a button) picks nothing.
#[cfg(target_os = "macos")]
fn pick_now(request: PickRequest, _parent: &Parent) -> Vec<String> {
    log::error!("no file dialog shown for {request:?}: macOS shows them as sheets, from commands, dialogs' OK and buttons only");
    Vec::new()
}

/// File → Show in Folder: select `path` in Finder / Explorer, or open its folder elsewhere.
fn reveal(path: &str) -> Result<(), String> {
    explorer_safe(path)?;
    reveal_command(path).spawn().map(|_| ()).map_err(|e| format!("can't show {path}: {e}"))
}

#[cfg(target_os = "macos")]
fn reveal_command(path: &str) -> std::process::Command {
    let mut c = std::process::Command::new("open");
    c.args(["-R", path]);
    c
}

#[cfg(windows)]
fn reveal_command(path: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt as _;
    // Explorer reads `/select,"path"` itself (the usual argument quoting breaks paths with spaces)
    // and needs backslashes.
    let mut c = std::process::Command::new("explorer");
    c.raw_arg(format!("/select,\"{}\"", path.replace('/', "\\")));
    c
}

#[cfg(not(any(target_os = "macos", windows)))]
fn reveal_command(path: &str) -> std::process::Command {
    let folder = std::path::Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let mut c = std::process::Command::new("xdg-open");
    c.arg(folder);
    c
}

/// Write a file the safe way: a failed write keeps the old file ([`fileio::write_atomic`]).
fn write_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        if path.starts_with("content://") {
            let ctx = ndk_context::android_context();
            let vm = unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }
                .map_err(|e| e.to_string())?;
            let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
            let context = unsafe { jni::objects::JObject::from_raw(ctx.context() as jni::sys::jobject) };

            let uri_string = env.new_string(path).map_err(|e| e.to_string())?;
            let uri_class = env.find_class("android/net/Uri").map_err(|e| e.to_string())?;
            let uri = env
                .call_static_method(
                    uri_class,
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[jni::objects::JValue::Object(&uri_string)],
                )
                .map_err(|e| e.to_string())?
                .l()
                .map_err(|e| e.to_string())?;

            let resolver = env
                .call_method(
                    &context,
                    "getContentResolver",
                    "()Landroid/content/ContentResolver;",
                    &[],
                )
                .map_err(|e| e.to_string())?
                .l()
                .map_err(|e| e.to_string())?;

            let output_stream = env
                .call_method(
                    &resolver,
                    "openOutputStream",
                    "(Landroid/net/Uri;)Ljava/io/OutputStream;",
                    &[jni::objects::JValue::Object(&uri)],
                )
                .map_err(|e| e.to_string())?
                .l()
                .map_err(|e| e.to_string())?;

            let byte_array = env.byte_array_from_slice(bytes).map_err(|e| e.to_string())?;


            env.call_method(
                &output_stream,
                "write",
                "([BII)V",
                &[
                    jni::objects::JValue::Object(&byte_array),
                    jni::objects::JValue::Int(0),
                    jni::objects::JValue::Int(bytes.len() as i32),
                ],
            ).map_err(|e| e.to_string())?;

            env.call_method(&output_stream, "close", "()V", &[]).map_err(|e| e.to_string())?;

            return Ok(());
        }
    }
    fileio::write_atomic(std::path::Path::new(path), bytes).map_err(|e| e.to_string())
}

/// Read a file the way [`write_file`] writes one: a `content://` document URI through the content
/// resolver (Scoped Storage), else the file system. This is what File › Open, Place and the links
/// panel read through, so a document a document provider hands over can be opened too.
fn read_file(path: &str) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "android")]
    {
        if path.starts_with("content://") {
            return read_content_uri(path);
        }
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// The bytes an `InputStream` read asks for at a time.
#[cfg(target_os = "android")]
const ANDROID_READ_CHUNK: usize = 64 * 1024;
/// The largest file read through a `content://` URI: a provider naming a giant file can't exhaust
/// memory.
#[cfg(target_os = "android")]
const ANDROID_MAX_READ: usize = 1 << 30;

/// Read a `content://` document URI through the content resolver, in chunks: the counterpart of
/// [`write_file`]'s `content://` branch. A document the provider won't open is an error.
#[cfg(target_os = "android")]
fn read_content_uri(path: &str) -> Result<Vec<u8>, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let context = unsafe { jni::objects::JObject::from_raw(ctx.context() as jni::sys::jobject) };

    let uri_string = env.new_string(path).map_err(|e| e.to_string())?;
    let uri_class = env.find_class("android/net/Uri").map_err(|e| e.to_string())?;
    let uri = env
        .call_static_method(
            uri_class,
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[jni::objects::JValue::Object(&uri_string)],
        )
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;

    let resolver = env
        .call_method(&context, "getContentResolver", "()Landroid/content/ContentResolver;", &[])
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;

    let stream = env
        .call_method(
            &resolver,
            "openInputStream",
            "(Landroid/net/Uri;)Ljava/io/InputStream;",
            &[jni::objects::JValue::Object(&uri)],
        )
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;
    if stream.is_null() {
        return Err(format!("can't read {path}"));
    }

    let mut out = Vec::new();
    let buf = env.new_byte_array(ANDROID_READ_CHUNK as i32).map_err(|e| e.to_string())?;
    loop {
        let read = env
            .call_method(&stream, "read", "([B)I", &[jni::objects::JValue::Object(&buf)])
            .map_err(|e| e.to_string())?
            .i()
            .map_err(|e| e.to_string())?;
        if read <= 0 {
            break;
        }
        let Ok(n) = usize::try_from(read) else { break };
        let chunk = env.convert_byte_array(&buf).map_err(|e| e.to_string())?;
        let Some(slice) = chunk.get(..n) else { break };
        out.extend_from_slice(slice);
        if out.len() > ANDROID_MAX_READ {
            let _ = env.call_method(&stream, "close", "()V", &[]);
            return Err(format!("{path} is larger than {ANDROID_MAX_READ} bytes"));
        }
    }
    let _ = env.call_method(&stream, "close", "()V", &[]);
    Ok(out)
}

/// Linux: show the dialog for `request` over `parent` on a thread of its own, answering on the
/// receiver. Shown on the UI thread, nothing would answer the compositor meanwhile, which then
/// offers to kill the window as not responding (#592).
#[cfg(not(any(target_os = "macos", target_os = "android")))]
fn start_pick(request: PickRequest, parent: &Parent, ui: &egui::Context) -> Option<std::sync::mpsc::Receiver<Vec<String>>> {
    let dialog = file_dialog(&request, parent);
    let (tx, rx) = std::sync::mpsc::channel();
    let ui = ui.clone();
    let parent = parent.clone();
    std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            // The app gone meanwhile has no use for the answer.
            let _ = tx.send(show_dialog(dialog, &request, &parent));
            ui.request_repaint();
        })
        .ok()?;
    Some(rx)
}

/// Whether the app can read and write files outside its own folders right now, asked of the
/// platform: `Environment.isExternalStorageManager()` (All files access, Android 11 and later),
/// or, where that method doesn't exist, whether the shared storage root can be listed (Android 10
/// and older with the storage permission granted).
#[cfg(target_os = "android")]
fn storage_access_granted() -> bool {
    if let Some(granted) = is_external_storage_manager() {
        return granted;
    }
    std::fs::read_dir("/storage/emulated/0").is_ok()
}

/// `android.os.Environment.isExternalStorageManager()`: `Some` where the platform has it (Android
/// 11+), `None` before then (the method is missing). The `NoSuchMethodError` a missing method
/// raises is cleared, so later JNI calls on the thread aren't upset by a pending exception.
#[cfg(target_os = "android")]
fn is_external_storage_manager() -> Option<bool> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let class = env.find_class("android/os/Environment").ok()?;
    let value = match env.call_static_method(class, "isExternalStorageManager", "()Z", &[]) {
        Ok(value) => value,
        Err(_) => {
            let _ = env.exception_clear();
            return None;
        }
    };
    value.z().ok()
}

/// The marker file that remembers the user already granted file access, next to the preferences.
#[cfg(target_os = "android")]
fn storage_flag_path() -> Option<std::path::PathBuf> {
    Some(super::prefs::prefs_path()?.parent()?.join(".file-access-granted"))
}

/// Whether the user already granted file access (the marker is there).
#[cfg(target_os = "android")]
fn storage_flag() -> bool {
    storage_flag_path().is_some_and(|p| p.exists())
}

/// Record (`true`) or forget (`false`) the grant. Written only once the platform's real status
/// confirmed it, so the flag never claims an access the app doesn't have.
#[cfg(target_os = "android")]
fn set_storage_flag(granted: bool) {
    let Some(path) = storage_flag_path() else { return };
    if granted {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, b"1");
    } else {
        let _ = std::fs::remove_file(&path);
    }
}

/// Open the system's All files access screen for the app (Android 11+). Older Android versions
/// granted storage on install, so there is nothing to open there.
#[cfg(target_os = "android")]
fn request_all_files_access() {
    let ctx = ndk_context::android_context();
    if let Ok(vm) = unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }
        && let Ok(mut env) = vm.attach_current_thread()
    {
        let context = unsafe { jni::objects::JObject::from_raw(ctx.context() as jni::sys::jobject) };
        if let Ok(intent_class) = env.find_class("android/content/Intent")
            && let Ok(action_str) = env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")
            && let Ok(intent) = env.new_object(intent_class, "(Ljava/lang/String;)V", &[jni::objects::JValue::Object(&action_str)])
        {
            if let Ok(pkg_mgr) = env.call_method(&context, "getPackageName", "()Ljava/lang/String;", &[])
                && let Ok(pkg_name_obj) = pkg_mgr.l()
            {
                let pkg_name = env.get_string(&jni::objects::JString::from(pkg_name_obj)).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let uri_str = format!("package:{}", pkg_name);
                if let Ok(uri_string) = env.new_string(&uri_str)
                    && let Ok(uri_class) = env.find_class("android/net/Uri")
                    && let Ok(uri) = env.call_static_method(uri_class, "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[jni::objects::JValue::Object(&uri_string)])
                    && let Ok(uri_obj) = uri.l()
                {
                    let _ = env.call_method(&intent, "setData", "(Landroid/net/Uri;)Landroid/content/Intent;", &[jni::objects::JValue::Object(&uri_obj)]);
                }
            }
            let _ = env.call_method(&context, "startActivity", "(Landroid/content/Intent;)V", &[jni::objects::JValue::Object(&intent)]);
        }
    }
}

/// Whether file access is granted; when it isn't, ask for it (once) and return `false`. The marker
/// records a grant only after the platform confirms it, so the request shows until the user allows
/// it and never again after.
#[cfg(target_os = "android")]
fn check_and_request_storage_permission() -> bool {
    if storage_access_granted() {
        if !storage_flag() {
            set_storage_flag(true);
        }
        return true;
    }
    if storage_flag() {
        set_storage_flag(false);
    }
    request_all_files_access();
    false
}

/// At each start: keep the remembered grant in step with the platform's real status, and ask for
/// file access when it is missing. Once the user allows it the marker stops the request from
/// showing at later starts (a grant taken away later forgets the marker and asks again).
#[cfg(target_os = "android")]
pub(crate) fn ensure_storage_access_on_start() {
    if storage_access_granted() {
        if !storage_flag() {
            set_storage_flag(true);
        }
    } else {
        if storage_flag() {
            set_storage_flag(false);
        }
        request_all_files_access();
    }
}

#[cfg(target_os = "android")]
struct AndroidBrowserSession {
    request: PickRequest,
    sender: std::sync::mpsc::Sender<Vec<String>>,
    current_dir: std::path::PathBuf,
    input_name: String,
}

#[cfg(target_os = "android")]
static ANDROID_SESSION: std::sync::Mutex<Option<AndroidBrowserSession>> = std::sync::Mutex::new(None);

/// The lower-case extensions `request`'s dialog lets the browser show (`None`: every file),
/// gathered from its file-type filters. A filter holding `*` allows every file.
#[cfg(target_os = "android")]
fn allowed_extensions(request: &PickRequest) -> Option<std::collections::HashSet<String>> {
    let pick = match request {
        PickRequest::Open(pick) | PickRequest::Save(pick) => pick,
        // Place takes any placeable file and a folder has no files: show them all.
        _ => return None,
    };
    if pick.filters.is_empty() {
        return None;
    }
    let mut set = std::collections::HashSet::new();
    for (_, exts) in &pick.filters {
        for ext in exts {
            if ext == "*" {
                return None;
            }
            set.insert(ext.trim_start_matches('.').to_lowercase());
        }
    }
    Some(set)
}

/// Whether `name` has one of `exts` (lower-case, without the dot), compared case-insensitively so
/// `.SVG` and `.VectorCraft` match as `.svg` and `.vectorcraft` do.
#[cfg(target_os = "android")]
fn name_has_extension(name: &str, exts: &std::collections::HashSet<String>) -> bool {
    std::path::Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e.to_lowercase()))
}

#[cfg(target_os = "android")]
pub fn render_android_browser(ui: &egui::Context) {
    let mut session_guard = match ANDROID_SESSION.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(session) = session_guard.as_mut() else {
        return;
    };

    let mut finished = false;
    let mut paths_to_send = Vec::new();

    let title = match &session.request {
        PickRequest::Open(_) => vectorcraft_ui_egui::i18n::t("Open File (Android)"),
        PickRequest::OpenMany => vectorcraft_ui_egui::i18n::t("Import Files (Android)"),
        PickRequest::Save(_) => vectorcraft_ui_egui::i18n::t("Save File (Android)"),
        PickRequest::Folder => vectorcraft_ui_egui::i18n::t("Select Folder (Android)"),
    };
    egui::Window::new(title)
    .collapsible(false)
    .resizable(true)
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button(format!("⬆ {}", vectorcraft_ui_egui::i18n::t("Up"))).clicked() {
                if let Some(parent) = session.current_dir.parent() {
                    session.current_dir = parent.to_path_buf();
                }
            }
            ui.label(session.current_dir.to_string_lossy());
        });

        ui.horizontal(|ui| {
            let base = std::path::Path::new("/storage/emulated/0");
            for name in ["Download", "Documents", "Pictures", "DCIM"] {
                let dir = base.join(name);
                if ui.button(name).clicked() && dir.exists() {
                    session.current_dir = dir;
                }
            }
        });

        ui.separator();

        let mut navigate_to = None;
        let mut select_file = None;
        let is_save = matches!(session.request, PickRequest::Save(_));
        // The types the dialog asked for: a Save dialog lists every file (so an existing one can be
        // replaced), the others show only the extensions they read, case-insensitively.
        let allowed = allowed_extensions(&session.request);

        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            if let Ok(entries) = std::fs::read_dir(&session.current_dir) {
                let mut items: Vec<_> = entries.filter_map(|e| e.ok()).collect();
                items.sort_by_key(|e| (!e.path().is_dir(), e.file_name().to_string_lossy().to_lowercase()));

                for entry in items {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if path.is_dir() {
                        if ui.selectable_label(false, format!("📁 {}", name)).clicked() {
                            navigate_to = Some(path);
                        }
                    } else {
                        // Files of a type the dialog didn't ask for stay hidden (folders always show).
                        if !is_save && allowed.as_ref().is_some_and(|set| !name_has_extension(&name, set)) {
                            continue;
                        }
                        if ui.selectable_label(false, format!("📄 {}", name)).clicked() {
                            if is_save {
                                session.input_name = name.clone();
                            } else {
                                select_file = Some(path.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
            } else {
                ui.label(vectorcraft_ui_egui::i18n::t("Cannot read directory (permission required)."));
                if ui.button(vectorcraft_ui_egui::i18n::t("Grant Storage Access Permission")).clicked() {
                    check_and_request_storage_permission();
                }
            }
        });

        if let Some(dir) = navigate_to {
            session.current_dir = dir;
        }

        if let Some(file) = select_file {
            paths_to_send.push(file);
            finished = true;
        }

        if is_save {
            ui.horizontal(|ui| {
                ui.label(vectorcraft_ui_egui::i18n::t("File Name:"));
                ui.text_edit_singleline(&mut session.input_name);
            });
        }

        ui.horizontal(|ui| {
            if is_save {
                if ui.button(vectorcraft_ui_egui::i18n::t("Save")).clicked() && !session.input_name.is_empty() {
                    let full_path = session.current_dir.join(&session.input_name);
                    paths_to_send.push(full_path.to_string_lossy().into_owned());
                    finished = true;
                }
            }
            if ui.button(vectorcraft_ui_egui::i18n::t("Cancel")).clicked() {
                finished = true;
            }
        });
    });

    if finished {
        let session = session_guard.take().unwrap();
        let _ = session.sender.send(paths_to_send);
        ui.request_repaint();
    } else {
        ui.request_repaint();
    }
}

#[cfg(target_os = "android")]
fn start_pick(request: PickRequest, _parent: &Parent, ui: &egui::Context) -> Option<std::sync::mpsc::Receiver<Vec<String>>> {
    check_and_request_storage_permission();
    let (tx, rx) = std::sync::mpsc::channel();
    let default_name = match &request {
        PickRequest::Save(pick) => pick.name.clone(),
        _ => String::new(),
    };
    if let Ok(mut guard) = ANDROID_SESSION.lock() {
        *guard = Some(AndroidBrowserSession {
            request,
            sender: tx,
            current_dir: std::path::PathBuf::from("/storage/emulated/0"),
            input_name: default_name,
        });
    }
    ui.request_repaint();
    Some(rx)
}

/// The paths a dialog shown as a sheet picks, once it closes.
#[cfg(target_os = "macos")]
type SheetAnswer = std::pin::Pin<Box<dyn std::future::Future<Output = Vec<String>> + Send>>;

/// macOS: show the dialog for `request` as a sheet on `parent`'s window, answering on the receiver
/// (#867). Shown in line, the panel ran AppKit's modal event loop inside winit's event handler: an
/// event winit had held back meanwhile (one came as a resize of the panel ended) then re-entered
/// the handler, and winit's panic there, inside an AppKit callback, aborted the app. The sheet
/// returns at once and the window keeps running; a thread of its own waits for the answer.
#[cfg(target_os = "macos")]
fn start_pick(request: PickRequest, parent: &Parent, ui: &egui::Context) -> Option<std::sync::mpsc::Receiver<Vec<String>>> {
    use winit::raw_window_handle::HasWindowHandle as _;
    // rfd runs the panel modally after all unless it has the running app's window to hold the
    // sheet (and from another thread it can't reach the window): no dialog then (`pick_now`).
    let mtm = objc2::MainThreadMarker::new();
    let running = mtm.is_some_and(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isRunning());
    let Some(window) = parent.as_ref().filter(|w| running && w.window_handle().is_ok()) else {
        log::error!("no window to show the file dialog on (main thread: {}, running: {running})", mtm.is_some());
        return None;
    };
    // The thread first, so the answer of a sheet once shown always has somewhere to go.
    let (sheet_tx, sheet_rx) = std::sync::mpsc::channel::<SheetAnswer>();
    let (tx, rx) = std::sync::mpsc::channel();
    let ui = ui.clone();
    std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            if let Ok(answer) = sheet_rx.recv() {
                // The app gone meanwhile has no use for the answer.
                let _ = tx.send(pollster::block_on(answer));
                ui.request_repaint();
            }
        })
        .ok()?;
    make_folder(&request);
    // The panel is built and the sheet is begun below, on the main thread (as it must).
    let dialog = dialog_for(rfd::AsyncFileDialog::new().parent(window), &request);
    let path = |f: &rfd::FileHandle| f.path().to_string_lossy().to_string();
    let answer: SheetAnswer = match request {
        PickRequest::Open(_) => {
            let picked = dialog.pick_file();
            Box::pin(async move { picked.await.iter().map(path).collect() })
        }
        PickRequest::OpenMany => {
            let picked = dialog.pick_files();
            Box::pin(async move { picked.await.unwrap_or_default().iter().map(path).collect() })
        }
        // A save panel with two or more named file types is built by `mac_save_format`, which sets
        // up its Format menu before the sheet begins (#866); rfd shows the others.
        PickRequest::Save(pick) => match mac_save_format::begin(window, &pick) {
            // The dialog thread blocks here until the sheet answers.
            Some(picked) => Box::pin(async move { picked.recv().unwrap_or_default() }),
            None => {
                // Nothing is added to the sheet once rfd has begun it: an accessory view set then
                // made recent macOS versions dismiss the sheet at once (#1800).
                let picked = dialog.save_file();
                Box::pin(async move { picked.await.iter().map(path).collect() })
            }
        },
        PickRequest::Folder => {
            let picked = dialog.pick_folder();
            Box::pin(async move { picked.await.iter().map(path).collect() })
        }
    };
    // The thread can't be gone: it waits for this. If it were, its receiver answers as cancelled.
    let _ = sheet_tx.send(answer);
    Some(rx)
}

/// The host's services; `ui` is woken when a file dialog answers.
pub(crate) fn services(parent: Parent, ui: egui::Context) -> Services {
    use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    let wayland = parent.as_ref().and_then(|w| w.window_handle().ok()).is_some_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)));
    // A window on X11 (XWayland included) reads a tablet pen's pressure itself (#764).
    #[cfg(target_os = "linux")]
    let x11 = parent
        .as_ref()
        .and_then(|w| w.window_handle().ok())
        .is_some_and(|h| matches!(h.as_raw(), RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)));
    let (clip, clip_probe) = (parent.clone(), parent.clone());
    let (p1, p2, p3, p4, p5) = (parent.clone(), parent.clone(), parent.clone(), parent.clone(), parent);
    #[cfg(target_os = "macos")]
    let sampled_ui = ui.clone();
    Services {
        pick_open: Some(Box::new(move |pick: &FilePick| pick_now(PickRequest::Open(pick.clone()), &p1).into_iter().next())),
        pick_open_multi: Some(Box::new(move || pick_now(PickRequest::OpenMany, &p2))),
        pick_save: Some(Box::new(move |pick: &FilePick| pick_now(PickRequest::Save(pick.clone()), &p3).into_iter().next())),
        // Linux shows dialogs on a thread of their own (#592), macOS as sheets (#867); Windows
        // dialogs run the window's events while they are open.
        start_pick: cfg!(unix).then(|| Box::new(move |request: PickRequest| start_pick(request, &p5, &ui)) as vectorcraft_ui_egui::picks::StartPick),
        dialogs_are_sheets: cfg!(target_os = "macos"),
        wayland,
        no_cursor_theme: wayland && cursor_theme::theme_missing(),
        #[cfg(target_os = "linux")]
        stylus: if x11 { tablet::start() } else { None },
        #[cfg(target_os = "android")]
        stylus: Some(super::android_stylus::start()),
        // macOS reads it from AppKit's events (#852).
        #[cfg(target_os = "macos")]
        stylus: mac_tablet::start(),
        // Windows reads it from the pen's pointer messages (`windows_stylus`).
        #[cfg(windows)]
        stylus: Some(windows_stylus::start()),
        read: Some(Box::new(|p: &str| read_file(p))),
        write: Some(Box::new(write_file)),
        exists: Some(Box::new(|p: &str| std::path::Path::new(p).exists())),

        // Background Save and Export write from a worker thread.
        write_shared: Some(std::sync::Arc::new(write_file)),
        // Native saves stream into the file as they are encoded.
        stream_shared: Some(std::sync::Arc::new(|p: &str, fill: &mut dyn FnMut(&mut dyn std::io::Write) -> std::io::Result<()>| {
            fileio::write_file_with(p, fill).map_err(|e| e.to_string())
        })),
        // Every format Copy offers and Paste reads (menu-bar Paste never sees egui's Paste event).
        system_clipboard: Some(clipboard::system_clipboard(clip)),
        // Linux checks whether Paste has something to take on a background thread: an X11 clipboard
        // owner that never answers holds a read for up to 4 s. Windows only asks which formats the
        // clipboard holds and macOS asks the pasteboard server, so they check in line.
        // The probe's handle is made on its own thread, from the window (`Send`), not its raw display.
        clipboard_probe: cfg!(target_os = "linux").then(|| Box::new(move || clipboard::system_clipboard(clip_probe)) as ClipboardProbeFactory),
        // Help → website / GitHub, About and Home links.
        open_url: Some(Box::new(|url: &str| {
            let _ = webbrowser::open(url);
        })),
        reveal: Some(Box::new(reveal)),
        // Links panel: Edit Original; Package: Show Package. Relink to Folder and Package pick folders.
        open_file: Some(Box::new(open_file)),
        pick_folder: Some(Box::new(move || pick_now(PickRequest::Folder, &p4).into_iter().next())),
        // Android: the folder picker's answer is a `content://` tree URI under Scoped Storage, so
        // the user's fonts folder is read through the document provider (`font_folder`), and the
        // permission it grants is kept across restarts.
        #[cfg(target_os = "android")]
        read_font_folder: Some(std::sync::Arc::new(crate::font_folder::read) as vectorcraft_ui_egui::FontFolderFn),
        // Sample Color from Screen: the system's color sampler.
        #[cfg(target_os = "macos")]
        screen_color: Some(mac_screen_color::sampler(sampled_ui)),
        // File → Print: the system's printers and print queue.
        print: Some(Box::new(printing::SystemPrint)),
        ..Default::default()
    }
}

/// Windows passes `path` to Explorer inside quotes it adds itself, so a path holding a quote (which
/// no Windows file name has) is refused rather than split into other arguments.
fn explorer_safe(path: &str) -> Result<(), String> {
    if cfg!(windows) && path.contains('"') { Err(format!("can't open {path}: the path contains a quotation mark")) } else { Ok(()) }
}

/// Edit Original, Show Package: open `path` (a file or a folder) in the system's default app for it.
fn open_file(path: &str) -> Result<(), String> {
    explorer_safe(path)?;
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt as _;
        let mut c = std::process::Command::new("explorer");
        c.raw_arg(format!("\"{}\"", path.replace('/', "\\")));
        c
    };
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(target_os = "android")]
    let mut c = std::process::Command::new("true");
    #[cfg(not(any(target_os = "macos", windows, target_os = "android")))]
    let mut c = std::process::Command::new("xdg-open");
    #[cfg(not(windows))]
    c.arg(path);
    c.spawn().map(|_| ()).map_err(|e| format!("can't open {path}: {e}"))
}
