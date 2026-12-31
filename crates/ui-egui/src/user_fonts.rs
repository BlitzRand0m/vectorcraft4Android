//! The user's own fonts folder (Type › Fonts Folder…): a folder the user picks, kept in the
//! `fontsFolder` preference, whose font files (.ttf, .otf, .ttc, .otc) — its subfolders included —
//! are listed with the device's own fonts.
//!
//! The folder is read through [`crate::Services::read_font_folder`], which the host installs: a
//! plain folder on the desktop and on Android at a path, and a folder the system's picker granted
//! as a `content://` tree URI on Android (Scoped Storage: its permission is made persistable, and
//! the tree is walked through `DocumentsContract` — `apps/vectorcraft/src/font_folder.rs`).
//!
//! The walk runs on a thread of its own, so a folder holding thousands of fonts doesn't stall a
//! frame; the frame its answer arrives in rebuilds the font list.

use std::sync::mpsc::Receiver;

use serde_json::{Value, json};

use crate::{VectorcraftApp, picks};

/// The UI command: pick a fonts folder (or take `folder`), keep it and read its fonts.
pub const COMMAND: &str = "ui.fontsFolder";

/// The UI command: stop reading the fonts folder (the `fontsFolder` preference is cleared).
pub const CLEAR: &str = "ui.fontsFolder.clear";

/// The most font files read from the folder, in all: a folder of thousands of fonts is read this
/// far at most (the host's reader applies it).
pub const MAX_FILES: usize = 20_000;

/// What a finished walk reports to the frame loop.
struct Done {
    /// The folder read: the preference may have changed meanwhile.
    folder: String,
    /// The families its font files added to the font list.
    faces: usize,
}

/// The app's fonts folder state ([`VectorcraftApp::user_fonts`]).
#[derive(Default)]
pub struct UserFonts {
    /// The folder whose fonts were read last (the empty string: no folder).
    scanned: Option<String>,
    /// The families the last walk added, while they are known.
    added: Option<usize>,
    /// The walk running on its own thread: its answer arrives once.
    reading: Option<Receiver<Done>>,
}

/// The folder the preference names, trimmed: empty for none.
pub fn folder(app: &VectorcraftApp) -> &str {
    app.session.prefs.fonts_folder.trim()
}

/// The chosen folder, when there is one: a path, or on Android a `content://` tree URI.
pub fn chosen(app: &VectorcraftApp) -> Option<String> {
    let f = folder(app);
    (!f.is_empty()).then(|| f.to_string())
}

/// The families the last walk added, while it is known (`None` while a walk runs, or before one).
pub fn added(app: &VectorcraftApp) -> Option<usize> {
    app.user_fonts.added
}

/// Whether the host can show a folder dialog (none on the web).
pub fn can_pick(app: &VectorcraftApp) -> bool {
    picks::can(app, &picks::PickRequest::Folder)
}

/// Once per start, read the folder a saved preference names: its fonts are listed beside the
/// device's own from the first frame the font menus are built in.
pub fn read_saved_at_start(app: &mut VectorcraftApp) {
    if app.user_fonts.scanned.as_deref() == Some(folder(app)) {
        return;
    }
    let f = folder(app).to_string();
    if f.is_empty() {
        app.user_fonts.scanned = Some(String::new());
        return;
    }
    start(app, &f);
}

/// `ui.fontsFolder`: pick the folder (or take `folder`), keep it in the `fontsFolder` preference
/// and read its fonts with their subfolders.
pub fn choose(app: &mut VectorcraftApp, folder: Option<String>) -> Result<Value, String> {
    let picked = match folder {
        Some(f) => f,
        // A dialog shown off the UI thread runs this command again with the answer it gave.
        None => picks::folder(app).ok_or("cancelled")?,
    };
    set(app, &picked)
}

/// Keep `folder` as the fonts folder and read its fonts.
pub fn set(app: &mut VectorcraftApp, folder: &str) -> Result<Value, String> {
    let folder = folder.trim();
    if folder.is_empty() {
        return clear(app);
    }
    // The preference carries the folder to the next start; the engine's own font scan reads it as
    // a folder path too (so a plain path is read there even before this walk answers).
    app.run("prefs.set", json!({ "key": "fontsFolder", "value": folder }))?;
    crate::prefs_dialog::snapshot(app);
    app.prefs_changed = true;
    start(app, folder);
    Ok(json!({ "folder": folder }))
}

/// `ui.fontsFolder.clear`: stop reading the fonts folder.
pub fn clear(app: &mut VectorcraftApp) -> Result<Value, String> {
    app.run("prefs.set", json!({ "key": "fontsFolder", "value": "" }))?;
    crate::prefs_dialog::snapshot(app);
    app.prefs_changed = true;
    app.user_fonts.scanned = Some(String::new());
    app.user_fonts.added = Some(0);
    Ok(json!({ "folder": "" }))
}

/// Read `folder`'s font files on a thread of its own: they are added to the font list when it
/// answers, and the list is rebuilt once then.
///
/// The engine's own font scan reads the `fontsFolder` preference as a folder path (with its
/// subfolders), so a plain path needs nothing more here: only what a file walk can't read goes
/// through the host's reader ([`Services::read_font_folder`] — on Android a `content://` tree
/// URI).
fn start(app: &mut VectorcraftApp, folder: &str) {
    // A walk still running belongs to a folder no longer chosen: its answer goes nowhere.
    app.user_fonts.reading = None;
    app.user_fonts.added = None;
    let Some(read) = app.services.read_font_folder.clone() else {
        // Read by the engine's scan; how many families it adds here is unknown.
        app.user_fonts.scanned = Some(folder.to_string());
        return;
    };
    let wanted = folder.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    let spawn = {
        let wanted = wanted.clone();
        std::thread::Builder::new().name("fonts-folder".into()).spawn(move || {
            let faces = add_fonts(&*read, &wanted);
            // The UI gone meanwhile has nowhere to show the answer.
            let _ = tx.send(Done { folder: wanted, faces });
        })
    };
    match spawn {
        Ok(_) => app.user_fonts.reading = Some(rx),
        // No thread could be started: the folder stays unscanned here, and the next choice reads
        // it again.
        Err(_) => app.user_fonts.scanned = None,
    }
}

/// The families the font files `read` lists for `folder` add to the font list.
fn add_fonts(read: &(dyn Fn(&str) -> Vec<Vec<u8>> + Send + Sync), folder: &str) -> usize {
    let db = vectorcraft_text::FontDb::global();
    let mut faces = 0;
    for bytes in read(folder) {
        faces += db.add_font(bytes);
    }
    if faces > 0 {
        log::info!("fonts folder: {faces} families added to the font list");
    }
    faces
}


/// Each frame: take the answer of a walk that finished, and keep the frame loop awake while one
/// runs.
pub fn poll(app: &mut VectorcraftApp, ctx: &egui::Context) {
    let Some(rx) = app.user_fonts.reading.take() else { return };
    match rx.try_recv() {
        Ok(done) => {
            app.user_fonts.added = Some(done.faces);
            // The preference may have been changed meanwhile: only the folder still chosen counts.
            if folder(app) == done.folder {
                app.user_fonts.scanned = Some(done.folder);
                if done.faces > 0 {
                    // The font menus list the new families, and type laid out in them follows.
                    let _ = app.run("text.rescanFonts", json!({}));
                }
            } else {
                app.user_fonts.scanned = None;
            }
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            app.user_fonts.reading = Some(rx);
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        // The walk's thread gone without an answer: the next choice reads again.
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
    }
}


