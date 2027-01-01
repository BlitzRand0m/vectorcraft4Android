//! Android: reading the user's fonts folder (Type › Fonts Folder…, `ui.fontsFolder`).
//!
//! Under Scoped Storage the system's folder picker hands out a `content://` tree URI instead of a
//! path, and its permission only lasts until the process ends unless it is taken as persistable
//! (`ContentResolver.takePersistableUriPermission`). The URI is what the `fontsFolder` preference
//! keeps; at each start the tree is walked here through `DocumentsContract` — its subfolders
//! included — and its `.ttf`, `.otf`, `.ttc` and `.otc` files join the device's own fonts.
//!
//! A folder at a plain path (the app's own storage, or a folder the storage permission covers) is
//! read from the file system, as on the desktop.
//!
//! JNI is an unsafe C API, hence the scoped `unsafe_code` allowance.
#![allow(unsafe_code)]

use std::path::PathBuf;

/// The most entries of a tree looked at, in all: a provider answering endlessly can't make the
/// walk run forever.
const MAX_ENTRIES: usize = 100_000;
/// How deep the tree (or folder) is walked.
const MAX_DEPTH: usize = 32;
/// The largest font file read (a collection of many faces can be large).
const MAX_BYTES: u64 = 256 << 20;
/// The largest chunk an `InputStream` read asks for.
const CHUNK: usize = 64 * 1024;

/// The font files of `folder` (its subfolders included), each read whole: a `content://` tree URI
/// the folder picker granted, or a plain path.
pub fn read(folder: &str) -> Vec<Vec<u8>> {
    if folder.starts_with("content://") {
        keep_permission(folder);
        read_tree(folder)
    } else {
        read_path(folder)
    }
}

/// Make the permission the folder picker granted for `uri` persistable, so the folder is still
/// readable at the next start. Only a `content://` tree needs it; anything else is left alone.
fn keep_permission(uri: &str) {
    let Some(mut env) = attach() else { return };
    let Some(context) = context() else { return };
    let Ok(tree) = parse_uri(&mut *env, uri) else { return };
    let resolver = env.call_method(&context, "getContentResolver", "()Landroid/content/ContentResolver;", &[]).ok().and_then(|v| v.l().ok());
    let Some(resolver) = resolver else { return };
    // Intent.FLAG_GRANT_READ_URI_PERMISSION = 0x00000001.
    const READ: i32 = 0x0000_0001;
    let _ = env.call_method(
        &resolver,
        "takePersistableUriPermission",
        "(Landroid/net/Uri;I)V",
        &[jni::objects::JValue::Object(&tree), jni::objects::JValue::Int(READ)],
    );
}

/// The app's Java VM, made once: `attach_current_thread` borrows the VM for as long as the guard
/// it returns lives, and [`attach`] hands that guard back to its caller, so the VM must outlive any
/// single call.
fn vm() -> Option<&'static jni::JavaVM> {
    static VM: std::sync::OnceLock<jni::JavaVM> = std::sync::OnceLock::new();
    if let Some(vm) = VM.get() {
        return Some(vm);
    }
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) }.ok()?;
    Some(VM.get_or_init(|| vm))
}

/// A Java environment for the calling thread, or none when the VM can't be reached. The thread
/// stays attached while the returned guard is held, and is detached again when the guard is
/// dropped: the guard lives as long as the caller uses the environment it gives access to.
fn attach() -> Option<jni::AttachGuard<'static>> {
    vm()?.attach_current_thread().ok()
}

/// The activity's context, as a JNI reference valid while the caller uses it.
fn context<'a>() -> Option<jni::objects::JObject<'a>> {
    let ctx = ndk_context::android_context();
    Some(unsafe { jni::objects::JObject::from_raw(ctx.context() as jni::sys::jobject) })
}

/// The font files of a `content://` tree URI, its subfolders included. Empty when the provider is
/// gone, or the permission was taken away.
fn read_tree(uri: &str) -> Vec<Vec<u8>> {
    let Some(mut env) = attach() else { return Vec::new() };
    let Some(context) = context() else { return Vec::new() };
    let Ok(tree) = parse_uri(&mut *env, uri) else { return Vec::new() };
    let Ok(root_id) = tree_document_id(&mut *env, &tree) else { return Vec::new() };
    let Ok(root) = child_doc(&mut *env, &tree, &root_id) else { return Vec::new() };
    let mut out = Vec::new();
    let mut stack = vec![(root, 0usize)];
    let mut seen = 0usize;
    while let Some((doc, depth)) = stack.pop() {
        if depth > MAX_DEPTH || seen >= MAX_ENTRIES || out.len() >= vectorcraft_ui_egui::user_fonts::MAX_FILES {
            break;
        }
        let Some(children) = children(&mut *env, &context, &doc) else { continue };
        for (id, name, mime) in children {
            seen += 1;
            if seen >= MAX_ENTRIES {
                break;
            }
            if mime == "vnd.android.document/directory" {
                if let Ok(child) = child_doc(&mut *env, &tree, &id) {
                    stack.push((child, depth + 1));
                }
            } else if is_font_name(&name) {
                if let Some(bytes) = read_document(&mut *env, &context, &tree, &id) {
                    out.push(bytes);
                }
            }
        }
    }
    out
}

/// Whether the document called `name` is a font file.
fn is_font_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".ttf", ".otf", ".ttc", ".otc"].iter().any(|ext| lower.ends_with(ext))
}

/// `android.net.Uri.parse(uri)`.
fn parse_uri<'a>(env: &mut jni::JNIEnv<'a>, uri: &str) -> jni::errors::Result<jni::objects::JObject<'a>> {
    let s = env.new_string(uri)?;
    let class = env.find_class("android/net/Uri")?;
    env.call_static_method(class, "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[jni::objects::JValue::Object(&s)])?.l()
}

/// `DocumentsContract.getTreeDocumentId(tree)`: the tree's root document.
fn tree_document_id(env: &mut jni::JNIEnv<'_>, tree: &jni::objects::JObject<'_>) -> jni::errors::Result<String> {
    let class = env.find_class("android/provider/DocumentsContract")?;
    let id = env
        .call_static_method(class, "getTreeDocumentId", "(Landroid/net/Uri;)Ljava/lang/String;", &[jni::objects::JValue::Object(tree)])?
        .l()?;
    let id = jni::objects::JString::from(id);
    Ok(env.get_string(&id)?.to_string_lossy().into_owned())
}

/// `DocumentsContract.buildDocumentUriUsingTree(tree, id)`.
fn child_doc<'a>(env: &mut jni::JNIEnv<'a>, tree: &jni::objects::JObject<'_>, id: &str) -> jni::errors::Result<jni::objects::JObject<'a>> {
    let id = env.new_string(id)?;
    let class = env.find_class("android/provider/DocumentsContract")?;
    env.call_static_method(
        class,
        "buildDocumentUriUsingTree",
        "(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;",
        &[jni::objects::JValue::Object(tree), jni::objects::JValue::Object(&id)],
    )?
    .l()
}

/// The columns [`children`] asks `DocumentsContract.query` for.
const COLUMNS: [&str; 3] = ["document_id", "display_name", "mime_type"];

/// The children of the document `doc`, as (document id, display name, MIME type): empty when the
/// provider answers nothing.
fn children(env: &mut jni::JNIEnv<'_>, context: &jni::objects::JObject<'_>, doc: &jni::objects::JObject<'_>) -> Option<Vec<(String, String, String)>> {
    let resolver = env.call_method(context, "getContentResolver", "()Landroid/content/ContentResolver;", &[]).ok()?.l().ok()?;
    let class = env.find_class("android/provider/DocumentsContract").ok()?;
    let projection = env.new_object_array(COLUMNS.len() as i32, "java/lang/String", jni::objects::JObject::null()).ok()?;
    for (i, name) in COLUMNS.iter().enumerate() {
        let s = env.new_string(name).ok()?;
        env.set_object_array_element(&projection, i as i32, &s).ok()?;
    }
    let null = jni::objects::JObject::null();
    let cursor = env
        .call_static_method(
            class,
            "query",
            "(Landroid/content/ContentResolver;Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            &[
                jni::objects::JValue::Object(&resolver),
                jni::objects::JValue::Object(doc),
                jni::objects::JValue::Object(&projection),
                jni::objects::JValue::Object(&null),
                jni::objects::JValue::Object(&null),
                jni::objects::JValue::Object(&null),
            ],
        )
        .ok()?
        .l()
        .ok()?;
    if cursor.is_null() {
        return None;
    }
    let mut out = Vec::new();
    while env.call_method(&cursor, "moveToNext", "()Z", &[]).ok().and_then(|v| v.z().ok()).unwrap_or(false) {
        let mut values = [String::new(), String::new(), String::new()];
        for (i, value) in values.iter_mut().enumerate() {
            let s = env
                .call_method(&cursor, "getString", "(I)Ljava/lang/String;", &[jni::objects::JValue::Int(i as i32)])
                .ok()
                .and_then(|v| v.l().ok())
                .filter(|s| !s.is_null());
            if let Some(s) = s {
                let s = jni::objects::JString::from(s);
                if let Ok(text) = env.get_string(&s) {
                    *value = text.to_string_lossy().into_owned();
                }
            }
        }
        let [id, name, mime] = values;
        if !id.is_empty() {
            out.push((id, name, mime));
        }
    }
    let _ = env.call_method(&cursor, "close", "()V", &[]);
    Some(out)
}

/// The bytes of the document `id` in the tree `tree`: none when it is empty, larger than
/// [`MAX_BYTES`], or can't be read.
fn read_document(env: &mut jni::JNIEnv<'_>, context: &jni::objects::JObject<'_>, tree: &jni::objects::JObject<'_>, id: &str) -> Option<Vec<u8>> {
    let doc = child_doc(env, tree, id).ok()?;
    let resolver = env.call_method(context, "getContentResolver", "()Landroid/content/ContentResolver;", &[]).ok()?.l().ok()?;
    // Its size first: a provider naming a giant size is never read.
    let fd = env
        .call_method(
            &resolver,
            "openAssetFileDescriptor",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;",
            &[jni::objects::JValue::Object(&doc), jni::objects::JValue::Object(&jni::objects::JObject::null())],
        )
        .ok()
        .and_then(|v| v.l().ok())
        .filter(|f| !f.is_null())?;
    let len = env.call_method(&fd, "getLength", "()J", &[]).ok().and_then(|v| v.j().ok()).unwrap_or(-1);
    let _ = env.call_method(&fd, "close", "()V", &[]);
    if len <= 0 || u64::try_from(len).ok()? > MAX_BYTES {
        return None;
    }
    let stream = env
        .call_method(&resolver, "openInputStream", "(Landroid/net/Uri;)Ljava/io/InputStream;", &[jni::objects::JValue::Object(&doc)])
        .ok()?
        .l()
        .ok()
        .filter(|s| !s.is_null())?;
    let mut out = Vec::new();
    let buf = env.new_byte_array(CHUNK as i32).ok()?;
    loop {
        let read = env.call_method(&stream, "read", "([B)I", &[jni::objects::JValue::Object(&buf)]).ok().and_then(|v| v.i().ok()).unwrap_or(0);
        let Ok(n) = usize::try_from(read) else { break };
        if n == 0 {
            break;
        }
        let Ok(chunk) = env.convert_byte_array(&buf) else { break };
        let Some(chunk) = chunk.get(..n) else { break };
        out.extend_from_slice(chunk);
        if out.len() as u64 > MAX_BYTES {
            break;
        }
    }
    let _ = env.call_method(&stream, "close", "()V", &[]);
    Some(out)
}

/// The font files of the folder at a plain `path`, its subfolders included: a folder the app's own
/// storage, or the storage permission, covers.
fn read_path(path: &str) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut stack = vec![(PathBuf::from(path), 0usize)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_DEPTH || seen >= MAX_ENTRIES || out.len() >= vectorcraft_ui_egui::user_fonts::MAX_FILES {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen >= MAX_ENTRIES {
                break;
            }
            let p = entry.path();
            if p.is_dir() {
                stack.push((p, depth + 1));
            } else if vectorcraft_text::is_font_file(&p) {
                let len = std::fs::metadata(&p).ok().map(|m| m.len()).unwrap_or(0);
                if len > 0
                    && len <= MAX_BYTES
                    && let Ok(bytes) = std::fs::read(&p)
                {
                    out.push(bytes);
                }
            }
        }
    }
    out
}




/// Copy the font files of a `content://` tree URI into the app's private storage, under a fresh
/// `files/fonts/<timestamp>/` folder, so they stay available offline. Fonts picked before stay:
/// a later pick adds a new subfolder and never removes the old ones. Returns the private
/// `files/fonts` root (what the `fontsFolder` preference keeps), or `None` when the app's files
/// folder can't be reached or the URI isn't a `content://` tree.
pub fn copy_to_private(uri: &str) -> Option<PathBuf> {
    if !uri.starts_with("content://") {
        return None;
    }
    let root = files_dir()?.join("fonts");
    std::fs::create_dir_all(&root).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut sub = root.join(format!("{stamp}"));
    let mut n = 0u32;
    while sub.exists() && n < 1000 {
        n += 1;
        sub = root.join(format!("{stamp}-{n}"));
    }
    std::fs::create_dir_all(&sub).ok()?;
    let mut env = attach()?;
    let context = context()?;
    let tree = parse_uri(&mut *env, uri).ok()?;
    let root_id = tree_document_id(&mut *env, &tree).ok()?;
    let top = child_doc(&mut *env, &tree, &root_id).ok()?;
    let mut stack = vec![(top, 0usize)];
    let mut seen = 0usize;
    let mut copied = 0usize;
    while let Some((doc, depth)) = stack.pop() {
        if depth > MAX_DEPTH || seen >= MAX_ENTRIES || copied >= vectorcraft_ui_egui::user_fonts::MAX_FILES {
            break;
        }
        let Some(children) = children(&mut *env, &context, &doc) else { continue };
        for (id, name, mime) in children {
            seen += 1;
            if seen >= MAX_ENTRIES {
                break;
            }
            if mime == "vnd.android.document/directory" {
                if let Ok(child) = child_doc(&mut *env, &tree, &id) {
                    stack.push((child, depth + 1));
                }
            } else if is_font_name(&name) {
                let dest = sub.join(unique_name(&sub, &name));
                if copy_document(&mut *env, &context, &tree, &id, &dest) {
                    copied += 1;
                }
            }
        }
    }
    Some(root)
}

/// The app's private files directory (`context.getFilesDir()`).
fn files_dir() -> Option<PathBuf> {
    let mut env = attach()?;
    let activity = context()?;
    let file = env.call_method(&activity, "getFilesDir", "()Ljava/io/File;", &[]).ok()?.l().ok()?;
    if file.is_null() {
        return None;
    }
    let path = env.call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[]).ok()?.l().ok()?;
    let path = env.get_string(&jni::objects::JString::from(path)).ok()?.to_string_lossy().into_owned();
    Some(PathBuf::from(path))
}

/// A file name for `name` (its last path component) that `dir` doesn't already hold, numbered
/// `Name-2.ttf`, `Name-3.ttf`… when it does.
fn unique_name(dir: &std::path::Path, name: &str) -> String {
    let clean = std::path::Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let clean = if clean.is_empty() { "font".to_string() } else { clean };
    if !dir.join(&clean).exists() {
        return clean;
    }
    let path = std::path::Path::new(&clean);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "font".into());
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1u32;
    while n <= 100_000 {
        let candidate = format!("{stem}-{n}{ext}");
        if !dir.join(&candidate).exists() {
            return candidate;
        }
        n += 1;
    }
    clean
}

/// Stream the document `id` of the tree `tree` into the file at `dest` (whole, capped at
/// [`MAX_BYTES`]) → whether it was written.
fn copy_document(env: &mut jni::JNIEnv<'_>, context: &jni::objects::JObject<'_>, tree: &jni::objects::JObject<'_>, id: &str, dest: &std::path::Path) -> bool {
    let Ok(doc) = child_doc(env, tree, id) else { return false };
    let Some(resolver) = env.call_method(context, "getContentResolver", "()Landroid/content/ContentResolver;", &[]).ok().and_then(|v| v.l().ok()) else {
        return false;
    };
    let Some(stream) = env
        .call_method(&resolver, "openInputStream", "(Landroid/net/Uri;)Ljava/io/InputStream;", &[jni::objects::JValue::Object(&doc)])
        .ok()
        .and_then(|v| v.l().ok())
        .filter(|s| !s.is_null())
    else {
        return false;
    };
    let Ok(mut file) = std::fs::File::create(dest) else {
        let _ = env.call_method(&stream, "close", "()V", &[]);
        return false;
    };
    let Ok(buf) = env.new_byte_array(CHUNK as i32) else { return false };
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
        if total > MAX_BYTES {
            break;
        }
    }
    let _ = env.call_method(&stream, "close", "()V", &[]);
    true
}

