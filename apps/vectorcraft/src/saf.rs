//! Android: the system file picker (Storage Access Framework) for every file dialog — Open, Save,
//! Export, Place (images) and the fonts folder.
//!
//! The picker is an Android `Activity` (`SafBridgeActivity`), because a `NativeActivity` never sees
//! `onActivityResult`: Rust calls the activity's static `start` (which runs the Intent on the UI
//! thread with `runOnUiThread`), the user picks in the system UI, and `onActivityResult` hands the
//! answer back here through [`Java_ai_storyteller_vectorcraft_SafBridgeActivity_nativeOnResult`].
//! The answer is kept in a [`Mutex`] ([`take`]) and read by the egui frame, never blocking the UI.
//!
//! The chosen documents stay `content://` URIs: the app's own reader and writer
//! ([`crate::host_services`]) already open them through the `ContentResolver`, so an opened document
//! is saved back where the user picked, and the permission the picker grants is made persistable by
//! `SafBridgeActivity` so it survives a restart. Only the fonts folder is copied: its files go to
//! the app's private `files/fonts/<timestamp>/`, so they stay available offline and are not lost
//! when another folder is chosen later.
//!
//! JNI is an unsafe C API, hence the scoped `unsafe_code` allowance.
#![allow(unsafe_code)]

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

/// `Intent` kind: open one document.
pub const KIND_OPEN: i32 = 0;
/// `Intent` kind: open several documents (Place).
pub const KIND_OPEN_MANY: i32 = 1;
/// `Intent` kind: create a document (save / export).
pub const KIND_SAVE: i32 = 2;
/// `Intent` kind: pick a folder tree (fonts).
pub const KIND_TREE: i32 = 3;

/// The largest file written through a `content://` URI: a save can't exhaust memory.
const MAX_WRITE: u64 = 2 << 30;
/// The chunk a temp-file copy reads at a time.
const CHUNK: usize = 64 * 1024;

/// What the picker answered.
pub struct SafResult {
    /// The request that asked ([`start`]'s id), so a late answer for another dialog is ignored.
    pub request_id: i32,
    /// `true` for a pick, `false` for a cancel or a failure (nothing changes then).
    pub ok: bool,
    /// The picked documents, as `content://` URIs.
    pub uris: Vec<String>,
    /// Their display names, in the same order.
    pub names: Vec<String>,
    /// Why the picker failed, when it did.
    pub error: Option<String>,
}

/// The answer not yet read by the frame ([`take`]).
static RESULT: Mutex<Option<SafResult>> = Mutex::new(None);
/// The id the next [`start`] asks on.
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

/// Store `result` for the frame to read. Never panics: it runs inside the JVM.
fn store(result: SafResult) {
    if let Ok(mut slot) = RESULT.lock() {
        *slot = Some(result);
    }
}

/// The answer that arrived since the last call, if any.
pub fn take() -> Option<SafResult> {
    RESULT.lock().ok().and_then(|mut slot| slot.take())
}

/// The app's Java VM, made once (an `AttachGuard` borrows it for as long as it lives).
fn vm() -> Option<&'static jni::JavaVM> {
    static VM: OnceLock<jni::JavaVM> = OnceLock::new();
    if let Some(vm) = VM.get() {
        return Some(vm);
    }
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }.ok()?;
    Some(VM.get_or_init(|| vm))
}

/// A Java environment for the calling thread, or none when the VM can't be reached.
fn attach() -> Option<jni::AttachGuard<'static>> {
    vm()?.attach_current_thread().ok()
}

/// The activity's context, as a JNI reference valid while the caller uses it.
fn context<'a>() -> Option<jni::objects::JObject<'a>> {
    let ctx = ndk_context::android_context();
    Some(unsafe { jni::objects::JObject::from_raw(ctx.context() as jni::sys::jobject) })
}


/// Ask the system picker for `kind` (`KIND_*`), filtering by `mime`, suggesting `title` (Save) and
/// starting in `initial_uri` when it isn't empty → the request id the answer carries, or `None` when
/// the picker couldn't be asked.
pub fn start(kind: i32, mime: &str, title: &str, initial_uri: &str) -> Option<i32> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut guard = attach()?;
    let env = &mut *guard;
    let activity = context()?;
    let class = env.find_class("ai/storyteller/vectorcraft/SafBridgeActivity").ok()?;
    let mime = env.new_string(mime).ok()?;
    let title = env.new_string(title).ok()?;
    let initial = env.new_string(initial_uri).ok()?;
    env.call_static_method(
        class,
        "start",
        "(Landroid/app/Activity;IILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        &[
            jni::objects::JValue::Object(&activity),
            jni::objects::JValue::Int(id),
            jni::objects::JValue::Int(kind),
            jni::objects::JValue::Object(&mime),
            jni::objects::JValue::Object(&title),
            jni::objects::JValue::Object(&initial),
        ],
    )
    .ok()?;
    Some(id)
}

/// `SafBridgeActivity.nativeOnResult`: the picker's answer, from the JVM's UI thread. The URIs and
/// display names arrive newline-joined (a document URI never holds a newline).
#[unsafe(no_mangle)]
pub extern "system" fn Java_ai_storyteller_vectorcraft_SafBridgeActivity_nativeOnResult(
    mut env: jni::JNIEnv<'_>,
    _this: jni::objects::JObject<'_>,
    request_id: jni::sys::jint,
    ok: jni::sys::jboolean,
    uris: jni::objects::JString<'_>,
    names: jni::objects::JString<'_>,
    error: jni::objects::JObject<'_>,
) {
    let uris = joined(&mut env, &uris);
    let names = joined(&mut env, &names);
    let error = if error.is_null() {
        None
    } else {
        env.get_string(&jni::objects::JString::from(error)).ok().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty())
    };
    store(SafResult { request_id, ok: ok != 0, uris, names, error });
}

/// The newline-separated entries of a Java `String`, empty ones left out.
fn joined(env: &mut jni::JNIEnv<'_>, value: &jni::objects::JString<'_>) -> Vec<String> {
    if value.is_null() {
        return Vec::new();
    }
    match env.get_string(value) {
        Ok(text) => text.to_string_lossy().split('\n').filter(|part| !part.is_empty()).map(str::to_string).collect(),
        Err(_) => Vec::new(),
    }
}


/// The app's private cache directory (`context.getCacheDir()`).
fn cache_dir() -> Option<PathBuf> {
    let mut guard = attach()?;
    let env = &mut *guard;
    let activity = context()?;
    let file = env.call_method(&activity, "getCacheDir", "()Ljava/io/File;", &[]).ok()?.l().ok()?;
    if file.is_null() {
        return None;
    }
    let path = env.call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
    let path = env.get_string(&jni::objects::JString::from(path)).ok()?.to_string_lossy().into_owned();
    Some(PathBuf::from(path))
}

/// Write what `fill` produces to the `content://` document `uri`, through `ContentResolver`: a save
/// streams into a private temp file and copies it over the picked document, because the encoders
/// write to a plain file. `Ok` once the document holds the bytes.
pub fn write_stream_to_content_uri(
    uri: &str,
    fill: &mut dyn FnMut(&mut dyn std::io::Write) -> std::io::Result<()>,
) -> Result<(), String> {
    let dir = cache_dir().ok_or("no cache directory")?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = dir.join(format!("saf-export-{nanos}.tmp"));
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        fill(&mut file)?;
        file.flush()?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("{uri}: {e}"));
    }
    let bytes = std::fs::read(&temp).map_err(|e| format!("{uri}: {e}"))?;
    let _ = std::fs::remove_file(&temp);
    if bytes.len() as u64 > MAX_WRITE {
        return Err(format!("{uri} is larger than {MAX_WRITE} bytes"));
    }
    write_bytes_to_content_uri(uri, &bytes)
}

/// Write `bytes` to the `content://` document `uri` through `ContentResolver.openOutputStream`.
fn write_bytes_to_content_uri(uri: &str, bytes: &[u8]) -> Result<(), String> {
    let mut guard = attach().ok_or("no JVM")?;
    let env = &mut *guard;
    let activity = context().ok_or("no context")?;
    let resolver = env
        .call_method(&activity, "getContentResolver", "()Landroid/content/ContentResolver;", &[])
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;
    let uri_obj = parse_uri(env, uri)?;
    let stream = env
        .call_method(&resolver, "openOutputStream", "(Landroid/net/Uri;)Ljava/io/OutputStream;", &[jni::objects::JValue::Object(&uri_obj)])
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;
    if stream.is_null() {
        return Err(format!("can't open {uri}"));
    }
    let mut offset = 0usize;
    while offset < bytes.len() {
        let end = (offset + CHUNK).min(bytes.len());
        let part = bytes.get(offset..end).ok_or("bad slice")?;
        let array = env.byte_array_from_slice(part).map_err(|e| e.to_string())?;
        env.call_method(
            &stream,
            "write",
            "([BII)V",
            &[jni::objects::JValue::Object(&array), jni::objects::JValue::Int(0), jni::objects::JValue::Int(part.len() as i32)],
        )
        .map_err(|e| e.to_string())?;
        offset = end;
    }
    let _ = env.call_method(&stream, "flush", "()V", &[]);
    let _ = env.call_method(&stream, "close", "()V", &[]);
    Ok(())
}

/// `android.net.Uri.parse(uri)`.
fn parse_uri<'a>(env: &mut jni::JNIEnv<'a>, uri: &str) -> Result<jni::objects::JObject<'a>, String> {
    let s = env.new_string(uri).map_err(|e| e.to_string())?;
    let class = env.find_class("android/net/Uri").map_err(|e| e.to_string())?;
    env.call_static_method(class, "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[jni::objects::JValue::Object(&s)])
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())
}

/// The app's private files directory (`context.getFilesDir()`).
fn files_dir() -> Option<PathBuf> {
    let mut guard = attach()?;
    let env = &mut *guard;
    let activity = context()?;
    let file = env.call_method(&activity, "getFilesDir", "()Ljava/io/File;", &[]).ok()?.l().ok()?;
    if file.is_null() {
        return None;
    }
    let path = env.call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
    let path = env.get_string(&jni::objects::JString::from(path)).ok()?.to_string_lossy().into_owned();
    Some(PathBuf::from(path))
}

/// Copy the `content://` document `uri` into the app's private `files/imports/` folder → the local
/// path. Place and other inserts read a plain file, so a picked document is copied first; a later
/// insert with the same name gets its own copy. `None` when it can't be read or written.
pub fn import_to_private(uri: &str) -> Option<String> {
    let dir = files_dir()?.join("imports");
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let name = PathBuf::from(uri.rsplit('/').next().unwrap_or("import"));
    let name = name.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "import".to_string());
    let dest = dir.join(format!("{stamp}-{name}"));
    copy_uri_to_file(uri, &dest).ok()?;
    Some(dest.to_string_lossy().into_owned())
}

/// Stream the `content://` document `uri` into the file at `dest`, capped at [`MAX_WRITE`].
fn copy_uri_to_file(uri: &str, dest: &std::path::Path) -> Result<(), String> {
    let mut guard = attach().ok_or("no JVM")?;
    let env = &mut *guard;
    let activity = context().ok_or("no context")?;
    let resolver = env
        .call_method(&activity, "getContentResolver", "()Landroid/content/ContentResolver;", &[])
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;
    let uri_obj = parse_uri(env, uri)?;
    let stream = env
        .call_method(&resolver, "openInputStream", "(Landroid/net/Uri;)Ljava/io/InputStream;", &[jni::objects::JValue::Object(&uri_obj)])
        .map_err(|e| e.to_string())?
        .l()
        .map_err(|e| e.to_string())?;
    if stream.is_null() {
        return Err(format!("can't open {uri}"));
    }
    let mut file = std::fs::File::create(dest).map_err(|e| format!("{uri}: {e}"))?;
    let buf = env.new_byte_array(CHUNK as i32).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    loop {
        let read = env.call_method(&stream, "read", "([B)I", &[jni::objects::JValue::Object(&buf)]).ok().and_then(|v| v.i().ok()).unwrap_or(0);
        let Ok(n) = usize::try_from(read) else { break };
        if n == 0 {
            break;
        }
        let Ok(chunk) = env.convert_byte_array(&buf) else { break };
        let Some(slice) = chunk.get(..n) else { break };
        if std::io::Write::write_all(&mut file, slice).is_err() {
            break;
        }
        total += n as u64;
        if total > MAX_WRITE {
            break;
        }
    }
    let _ = env.call_method(&stream, "close", "()V", &[]);
    Ok(())
}


