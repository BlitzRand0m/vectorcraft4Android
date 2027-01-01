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

/// File dialogs on Android go through the system picker (`crate::saf`), shown off the UI thread by
/// [`start_pick`]; this in-line fallback asks for none, which reads as a cancel.
#[cfg(target_os = "android")]
fn pick_now(_request: PickRequest, _parent: &Parent) -> Vec<String> {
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

#[cfg(target_os = "android")]
struct AndroidSession {
    request: PickRequest,
    /// The id `crate::saf::start` asked on: an answer for another request is ignored.
    request_id: i32,
    sender: std::sync::mpsc::Sender<Vec<String>>,
}

#[cfg(target_os = "android")]
static ANDROID_SESSION: std::sync::Mutex<Option<AndroidSession>> = std::sync::Mutex::new(None);

/// Each frame: the built-in file browser (when the system picker can't run) and the system
/// picker's answer (`crate::saf`), handed to whoever asked, without ever blocking the UI.
#[cfg(target_os = "android")]
pub fn render_android_browser(ui: &egui::Context) {
    render_android_files(ui);
    let Some(result) = crate::saf::take() else { return };
    let mut guard = match ANDROID_SESSION.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(session) = guard.as_ref() else { return };
    if session.request_id != result.request_id {
        return;
    }
    let Some(session) = guard.take() else { return };
    let answer = saf_answer(&session.request, &result);
    let _ = session.sender.send(answer);
    ui.request_repaint();
}

/// The paths the picker's answer gives for `request`: the picked documents' `content://` URIs (which
/// the app reads and writes through the `ContentResolver`), the fonts folder's private root once its
/// files are copied in, or none when the pick was cancelled.
#[cfg(target_os = "android")]
fn saf_answer(request: &PickRequest, result: &crate::saf::SafResult) -> Vec<String> {
    if !result.ok {
        return Vec::new();
    }
    match request {
        // The fonts folder: copy its files into the app's private storage and keep that folder, so a
        // later pick adds to them and none are lost.
        PickRequest::Folder => result
            .uris
            .first()
            .and_then(|uri| super::font_folder::copy_to_private(uri))
            .map(|root| vec![root.to_string_lossy().into_owned()])
            .unwrap_or_default(),
        // A save writes straight back to the document the user picked.
        PickRequest::Save(_) => result.uris.first().cloned().into_iter().collect(),
        // Open reads through the ContentResolver, so the URI is the path (and Save writes back to it).
        PickRequest::Open(_) => result.uris.clone(),
        // Place inserts from a plain file: copy each picked document into the app's private storage.
        PickRequest::OpenMany => result.uris.iter().filter_map(|uri| crate::saf::import_to_private(uri)).collect(),
    }
}


#[cfg(target_os = "android")]
fn start_pick(request: PickRequest, _parent: &Parent, ui: &egui::Context) -> Option<std::sync::mpsc::Receiver<Vec<String>>> {
    let (kind, mime, title) = saf_intent(&request);
    let (tx, rx) = std::sync::mpsc::channel();
    match crate::saf::start(kind, &mime, &title, "") {
        Some(request_id) => {
            if let Ok(mut guard) = ANDROID_SESSION.lock() {
                *guard = Some(AndroidSession { request, request_id, sender: tx });
            }
        }
        // No system picker (the Kotlin bridge activity isn't in the APK): the built-in browser
        // lists the shared storage directly, which All files access allows.
        None => {
            log::warn!("the system file picker is unavailable; using the built-in file browser");
            open_browser(request, tx);
        }
    }
    ui.request_repaint();
    Some(rx)
}

/// The built-in file browser, shown when the system picker can't be started. It reads the storage
/// directly (the All files access permission granted at the first launch) and answers on the
/// channel the picker would have answered on.
#[cfg(target_os = "android")]
struct AndroidBrowser {
    request: PickRequest,
    sender: std::sync::mpsc::Sender<Vec<String>>,
    dir: std::path::PathBuf,
    entries: Vec<(String, bool)>,
    name: String,
    selected: Option<String>,
    error: Option<String>,
}

#[cfg(target_os = "android")]
static BROWSER: std::sync::Mutex<Option<AndroidBrowser>> = std::sync::Mutex::new(None);

#[cfg(target_os = "android")]
impl AndroidBrowser {
    /// Read `dir` again: folders first, then files, names in lower case order, hidden ones left out.
    fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        let rd = match std::fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };
        for entry in rd.flatten().take(2000) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            self.entries.push((name, is_dir));
        }
        self.entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    }

    /// The window's title for the request.
    fn title(&self) -> String {
        use vectorcraft_ui_egui::i18n::t;
        let title = match &self.request {
            PickRequest::Open(_) => t("Open"),
            PickRequest::OpenMany => t("Place"),
            PickRequest::Save(_) => t("Save As"),
            PickRequest::Folder => t("Select Folder"),
        };
        title.to_string()
    }
}

/// The folder the built-in browser starts in: the shared storage, else the app's own folder.
#[cfg(target_os = "android")]
fn android_start_dir() -> std::path::PathBuf {
    for candidate in ["/storage/emulated/0", "/sdcard", "/storage/emulated/0/Documents", "/storage/emulated/0/Download"] {
        let path = std::path::PathBuf::from(candidate);
        if path.is_dir() {
            return path;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"))
}

/// Show the built-in browser for `request`, answering on `sender`.
#[cfg(target_os = "android")]
fn open_browser(request: PickRequest, sender: std::sync::mpsc::Sender<Vec<String>>) {
    let folder = match &request {
        PickRequest::Open(pick) | PickRequest::Save(pick) => pick.folder.clone(),
        PickRequest::OpenMany | PickRequest::Folder => None,
    };
    let dir = folder.map(std::path::PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(android_start_dir);
    let name = match &request {
        PickRequest::Save(pick) => pick.name.clone(),
        _ => String::new(),
    };
    let mut browser = AndroidBrowser { request, sender, dir, entries: Vec::new(), name, selected: None, error: None };
    browser.refresh();
    if let Ok(mut guard) = BROWSER.lock() {
        *guard = Some(browser);
    }
}

/// The extensions the request filters by (lower case, without the dot): empty = every file.
#[cfg(target_os = "android")]
fn browser_extensions(request: &PickRequest) -> Vec<String> {
    let mut exts: Vec<String> = Vec::new();
    let mut add = |list: &[String]| {
        for ext in list {
            let ext = ext.trim_start_matches('.').to_ascii_lowercase();
            if !ext.is_empty() && !exts.contains(&ext) {
                exts.push(ext);
            }
        }
    };
    match request {
        PickRequest::Open(pick) | PickRequest::Save(pick) => {
            for (_, list) in &pick.filters {
                add(list);
            }
        }
        PickRequest::OpenMany => {
            for (_, list) in fileio::place_filters() {
                let list: Vec<String> = list.iter().map(|ext| (*ext).to_string()).collect();
                add(&list);
            }
        }
        PickRequest::Folder => {}
    }
    exts
}

/// Whether `name` passes the browser's extension filter.
#[cfg(target_os = "android")]
fn browser_name_allowed(name: &str, exts: &[String]) -> bool {
    if exts.is_empty() {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    exts.iter().any(|ext| lower.ends_with(&format!(".{ext}")))
}

/// The built-in browser's window: folder list, file name for a save, Cancel and confirm.
#[cfg(target_os = "android")]
fn render_android_files(ui: &egui::Context) {
    use vectorcraft_ui_egui::i18n::t;
    let Some(mut browser) = BROWSER.lock().ok().and_then(|mut guard| guard.take()) else { return };
    let exts = browser_extensions(&browser.request);
    let mut answer: Option<Vec<String>> = None;
    let mut keep = true;
    egui::Window::new(browser.title())
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ui, |ui| {
            ui.set_min_width(340.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("Up")).clicked() {
                    if let Some(parent) = browser.dir.parent() {
                        browser.dir = parent.to_path_buf();
                        browser.selected = None;
                        browser.refresh();
                    }
                }
                ui.label(browser.dir.display().to_string());
                if ui.button(t("Permissions")).clicked() {
                    crate::saf::request_storage_permissions_again();
                }
            });
            if let Some(err) = &browser.error {
                ui.colored_label(ui.visuals().error_fg_color, err);
            }
            let entries = browser.entries.clone();
            let mut go_into: Option<String> = None;
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (name, is_dir) in &entries {
                    let selected = !*is_dir && browser.selected.as_deref() == Some(name.as_str());
                    let text = if *is_dir { format!("{name}/") } else { name.clone() };
                    // A file outside the request's types stays visible (dimmed) so a wrong filter
                    // never makes a folder look empty; the engine reports a type it can't read.
                    let supported = *is_dir || browser_name_allowed(name, &exts);
                    let text = if supported { egui::RichText::new(text) } else { egui::RichText::new(text).weak() };
                    if ui.selectable_label(selected, text).clicked() {
                        if *is_dir {
                            go_into = Some(name.clone());
                        } else {
                            browser.selected = Some(name.clone());
                        }
                    }
                }
            });
            if let Some(name) = go_into {
                browser.dir.push(name);
                browser.selected = None;
                browser.refresh();
            }
            if matches!(browser.request, PickRequest::Save(_)) {
                ui.horizontal(|ui| {
                    ui.label(t("File name"));
                    ui.text_edit_singleline(&mut browser.name);
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(t("Cancel")).clicked() {
                    keep = false;
                    answer = Some(Vec::new());
                }
                let trimmed = browser.name.trim().to_string();
                let (confirm, label) = match &browser.request {
                    PickRequest::Folder => (Some(browser.dir.clone()), t("Select Folder")),
                    PickRequest::Save(_) => {
                        if trimmed.is_empty() {
                            (None, t("Save"))
                        } else {
                            (Some(browser.dir.join(trimmed)), t("Save"))
                        }
                    }
                    PickRequest::Open(_) | PickRequest::OpenMany => {
                        (browser.selected.as_ref().map(|name| browser.dir.join(name)), t("Open"))
                    }
                };
                if let Some(path) = confirm {
                    if ui.button(label).clicked() {
                        keep = false;
                        answer = Some(vec![path.to_string_lossy().into_owned()]);
                    }
                }
            });
        });
    if let Some(answer) = answer {
        let _ = browser.sender.send(answer);
        ui.request_repaint();
    } else if keep {
        if let Ok(mut guard) = BROWSER.lock() {
            *guard = Some(browser);
        }
    }
}

/// The picker intent `request` needs: its kind (`crate::saf::KIND_*`), the MIME type to filter by,
/// and the name a Save suggests.
#[cfg(target_os = "android")]
fn saf_intent(request: &PickRequest) -> (i32, String, String) {
    match request {
        PickRequest::Save(pick) => {
            let mime = pick.filters.first().and_then(|(_, exts)| exts.first()).map(|ext| mime_of(ext).to_string()).unwrap_or_else(|| "application/octet-stream".to_string());
            (crate::saf::KIND_SAVE, mime, pick.name.clone())
        }
        PickRequest::Open(pick) => (crate::saf::KIND_OPEN, mime_for(&pick.filters), String::new()),
        // Place: every placeable file (images, SVG, PDF…), so no single MIME filter.
        PickRequest::OpenMany => (crate::saf::KIND_OPEN_MANY, "*/*".to_string(), String::new()),
        PickRequest::Folder => (crate::saf::KIND_TREE, String::new(), String::new()),
    }
}

/// The MIME type to filter an Open picker by: `image/*` when every extension is an image, else `*/*`
/// so every file the dialog lists stays selectable.
#[cfg(target_os = "android")]
fn mime_for(filters: &[(String, Vec<String>)]) -> String {
    let mut any = false;
    let mut all_image = true;
    for (_, exts) in filters {
        for ext in exts {
            any = true;
            if !mime_of(ext).starts_with("image/") {
                all_image = false;
            }
        }
    }
    if any && all_image { "image/*".to_string() } else { "*/*".to_string() }
}

/// The MIME type of a file extension (without the dot), for the picker's filter;
/// `application/octet-stream` for the types Android has none for (the native document).
#[cfg(target_os = "android")]
fn mime_of(ext: &str) -> &'static str {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    match ext.as_str() {
        "svg" | "svgz" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "tif" | "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "psd" => "image/vnd.adobe.photoshop",
        "pdf" | "ai" | "ait" => "application/pdf",
        "eps" => "application/postscript",
        "txt" => "text/plain",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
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
        // Native saves stream into the file as they are encoded. On Android a `content://` target is
        // written through the ContentResolver (a private temp file, then copied over the document).
        stream_shared: Some(std::sync::Arc::new(|p: &str, fill: &mut dyn FnMut(&mut dyn std::io::Write) -> std::io::Result<()>| {
            #[cfg(target_os = "android")]
            if p.starts_with("content://") {
                return crate::saf::write_stream_to_content_uri(p, fill);
            }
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
