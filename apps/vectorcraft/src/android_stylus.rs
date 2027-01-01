//! Android drawing tablets & styluses (e.g. Huawei MatePad 11.5 with M-Pencil, S-Pen, USI).
//!
//! Android delivers stylus events through [`android.view.MotionEvent`] (or `AMotionEvent` in the
//! NDK) with distinct tool types (`TOOL_TYPE_STYLUS`, `TOOL_TYPE_ERASER`, `TOOL_TYPE_FINGER`),
//! normalized pressure (`AXIS_PRESSURE` 0.0..1.0), tilt angle (`AXIS_TILT`), orientation/bearing
//! (`AXIS_ORIENTATION`), and high-frequency historical sample batches (120Hz/240Hz).
//!
//! This module translates those native motion events into VectorCraft's [`StylusFeed`] and
//! [`touch`] routing:
//! - Stylus contact and hover write directly to the canvas's [`StylusFeed`].
//! - Hovering (`ACTION_HOVER_MOVE`) updates the pen pose with 0 pressure so cursor overlays appear.
//! - The eraser tool type or the barrel/side button selects the Eraser tool.
//! - When a stylus has been seen, touch events from fingers or resting palms only navigate
//!   (pan, zoom, multi-touch undo/redo) and never trigger drawing strokes on the canvas.
//! - Pure event mapping functions are decoupled from NDK types so the complete test suite runs on
//!   any platform.

use std::cell::RefCell;
use std::f32::consts::PI;
use std::sync::OnceLock;

use egui::{Event, PointerButton};
use serde_json::{Value, json};
use vectorcraft_ui_egui::i18n::t;
use vectorcraft_ui_egui::stylus::{PenPose, PenSample, StylusFeed};
use vectorcraft_ui_egui::touch::{self, Source};

use super::{fileio, prefs};

/// Android `MotionEvent` action constants.
pub const ACTION_DOWN: u32 = 0;
pub const ACTION_UP: u32 = 1;
pub const ACTION_MOVE: u32 = 2;
pub const ACTION_CANCEL: u32 = 3;
pub const ACTION_POINTER_DOWN: u32 = 5;
pub const ACTION_POINTER_UP: u32 = 6;
pub const ACTION_HOVER_MOVE: u32 = 7;
pub const ACTION_HOVER_ENTER: u32 = 9;
pub const ACTION_HOVER_EXIT: u32 = 10;

/// Android `MotionEvent` tool types.
pub const TOOL_TYPE_UNKNOWN: u32 = 0;
pub const TOOL_TYPE_FINGER: u32 = 1;
pub const TOOL_TYPE_STYLUS: u32 = 2;
pub const TOOL_TYPE_MOUSE: u32 = 3;
pub const TOOL_TYPE_ERASER: u32 = 4;

/// Android `MotionEvent` button state constants.
pub const BUTTON_PRIMARY: u32 = 1 << 0;
pub const BUTTON_SECONDARY: u32 = 1 << 1;
pub const BUTTON_TERTIARY: u32 = 1 << 2;
pub const BUTTON_BACK: u32 = 1 << 3;
pub const BUTTON_FORWARD: u32 = 1 << 4;
pub const BUTTON_STYLUS_PRIMARY: u32 = 1 << 5;
pub const BUTTON_STYLUS_SECONDARY: u32 = 1 << 6;

/// A decoupled snapshot of an Android pointer event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AndroidPointerSample {
    /// Screen X position in pixels/points.
    pub x: f32,
    /// Screen Y position in pixels/points.
    pub y: f32,
    /// Pressure in 0.0..=1.0 range (from `AXIS_PRESSURE`).
    pub pressure: f32,
    /// Tilt angle in radians from perpendicular (from `AXIS_TILT`, 0.0 to PI/2).
    pub tilt_radians: f32,
    /// Clockwise orientation angle in radians from vertical (from `AXIS_ORIENTATION`, -PI to PI).
    pub orientation_radians: f32,
    /// Tool type (`TOOL_TYPE_STYLUS`, `TOOL_TYPE_ERASER`, `TOOL_TYPE_FINGER`, `TOOL_TYPE_MOUSE`).
    pub tool_type: u32,
    /// Button state bitfield (`BUTTON_PRIMARY`, `BUTTON_SECONDARY`, `BUTTON_STYLUS_PRIMARY`, etc.).
    pub button_state: u32,
    /// Motion action (`ACTION_DOWN`, `ACTION_MOVE`, `ACTION_UP`, `ACTION_HOVER_MOVE`, etc.).
    pub action: u32,
    /// Pointer ID (for multi-touch tracking).
    pub pointer_id: i32,
    /// Major axis of the contact patch in screen points (AXIS_TOUCH_MAJOR, divided by the display
    /// density): palm rejection reads it. 0 when the device reports none.
    pub touch_major: f32,
    /// Minor axis of the contact patch in screen points (AXIS_TOUCH_MINOR). 0 when unread.
    pub touch_minor: f32,
}

impl AndroidPointerSample {
    /// The contact is a finger on the touch screen (not a pen, not a mouse).
    pub fn is_touch(&self) -> bool {
        self.tool_type == TOOL_TYPE_FINGER
    }

    /// The contact is a pen (a stylus, either end): `is_touch` and `is_mouse` say the others.
    pub fn is_pen(&self) -> bool {
        matches!(self.tool_type, TOOL_TYPE_STYLUS | TOOL_TYPE_ERASER)
    }

    /// The contact is a mouse.
    pub fn is_mouse(&self) -> bool {
        self.tool_type == TOOL_TYPE_MOUSE
    }
}

impl Default for AndroidPointerSample {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            pressure: 0.0,
            tilt_radians: 0.0,
            orientation_radians: 0.0,
            tool_type: TOOL_TYPE_UNKNOWN,
            button_state: 0,
            action: ACTION_MOVE,
            pointer_id: 0,
            touch_major: 0.0,
            touch_minor: 0.0,
        }
    }
}

/// The pen feed written by Android motion event handlers.
static FEED: OnceLock<StylusFeed> = OnceLock::new();

/// Returns the singleton [`StylusFeed`] for Android.
pub fn start() -> StylusFeed {
    FEED.get_or_init(StylusFeed::on_ui_thread).clone()
}

/// The most custom binds the drawer keeps.
pub const MAX_BINDS: usize = 64;
/// The longest name a bind has.
const MAX_BIND_LABEL: usize = 80;
/// The longest value a bind keeps.
const MAX_BIND_VALUE: usize = 80;
/// The characters a bind's tile shows: a longer name is cut short and ends with `…`.
const TILE_CHARS: usize = 5;
/// The most keys one bind sends.
const MAX_BIND_KEYS: usize = 8;
/// The file the drawer keeps its open state, its handle's place and its binds in, next to `ui.json`
/// in the settings folder.
const STORE_FILE: &str = "stylus_drawer.json";

/// The colours of the overlay — the drawer, its handle and its on-screen keyboard: the interface
/// palette, never a colour of its own.
mod palette {
    use egui::Color32;

    /// #303031: the panel's background, its fields and its pressed toggle keys.
    pub const PANEL: Color32 = Color32::from_rgb(0x30, 0x30, 0x31);
    /// #686868: secondary surfaces, dividers and outlines.
    pub const SURFACE: Color32 = Color32::from_rgb(0x68, 0x68, 0x68);
    /// #366cb3: primary accents — the active button and the picked bind's outline.
    pub const PRIMARY: Color32 = Color32::from_rgb(0x36, 0x6c, 0xb3);
    /// #518ecb: the text selection, and the hover and focus accents.
    pub const ACCENT: Color32 = Color32::from_rgb(0x51, 0x8e, 0xcb);
    /// #51667c: the picked row of a list.
    pub const SELECTED: Color32 = Color32::from_rgb(0x51, 0x66, 0x7c);
    /// #c8c7c7: text, icons and check marks.
    pub const TEXT: Color32 = Color32::from_rgb(0xc8, 0xc7, 0xc7);
}

/// The handle's width and height: a small tab against the right edge.
const HANDLE_W: f32 = 18.0;
const HANDLE_H: f32 = 46.0;
/// How far the handle stays from the screen's top and bottom: the system's edge gestures keep the
/// corners.
const HANDLE_MARGIN: f32 = 56.0;
/// How long the handle is held before it is dragged rather than tapped (seconds).
const HANDLE_LONG_PRESS: f64 = 0.45;
/// The least time between two taps of the handle, and after a drag (seconds).
const TAP_COOLDOWN: f64 = 0.35;
/// The least time between two changes of the binds (seconds).
const ACTION_COOLDOWN: f64 = 0.15;
/// The width of the drawer's contents: a tile and its two controls, with room to spare.
const DRAWER_W: f32 = 118.0;
/// The width of a bind's tile and of its edit and delete controls; the height of a row.
const TILE_W: f32 = 58.0;
const CONTROL_W: f32 = 20.0;
const ROW_H: f32 = 24.0;
/// The height of a key of the on-screen keyboard and the width of its letter keys.
const KEY_H: f32 = 23.0;
const KEY_W: f32 = 22.0;
/// The width of the on-screen keyboard: its longest row of ten keys.
const KEYBOARD_W: f32 = KEY_W * 10.0 + 2.0 * 9.0;

/// The keys a bind's chord holds, with the names it saves and shows them under.
const CHORD_KEYS: &[(egui::Key, &str)] = &[
    (egui::Key::A, "A"),
    (egui::Key::B, "B"),
    (egui::Key::C, "C"),
    (egui::Key::D, "D"),
    (egui::Key::E, "E"),
    (egui::Key::F, "F"),
    (egui::Key::G, "G"),
    (egui::Key::H, "H"),
    (egui::Key::I, "I"),
    (egui::Key::J, "J"),
    (egui::Key::K, "K"),
    (egui::Key::L, "L"),
    (egui::Key::M, "M"),
    (egui::Key::N, "N"),
    (egui::Key::O, "O"),
    (egui::Key::P, "P"),
    (egui::Key::Q, "Q"),
    (egui::Key::R, "R"),
    (egui::Key::S, "S"),
    (egui::Key::T, "T"),
    (egui::Key::U, "U"),
    (egui::Key::V, "V"),
    (egui::Key::W, "W"),
    (egui::Key::X, "X"),
    (egui::Key::Y, "Y"),
    (egui::Key::Z, "Z"),
    (egui::Key::Num0, "0"),
    (egui::Key::Num1, "1"),
    (egui::Key::Num2, "2"),
    (egui::Key::Num3, "3"),
    (egui::Key::Num4, "4"),
    (egui::Key::Num5, "5"),
    (egui::Key::Num6, "6"),
    (egui::Key::Num7, "7"),
    (egui::Key::Num8, "8"),
    (egui::Key::Num9, "9"),
    (egui::Key::Space, "Space"),
    (egui::Key::Enter, "Enter"),
    (egui::Key::Escape, "Esc"),
    (egui::Key::Backspace, "Backspace"),
    (egui::Key::Delete, "Delete"),
];

/// The name `key` is saved and shown under (`None` for a key a bind can't hold).
fn key_name(key: egui::Key) -> Option<&'static str> {
    CHORD_KEYS.iter().find(|(k, _)| *k == key).map(|(_, name)| *name)
}

/// The key a bind's saved name stands for.
fn key_from_name(name: &str) -> Option<egui::Key> {
    CHORD_KEYS.iter().find(|(_, n)| *n == name).map(|(k, _)| *k)
}

/// The label of a chord the user didn't name: its modifiers and keys, e.g. `Ctrl+Shift+Z`.
fn chord_label(keys: &[egui::Key], shift: bool, ctrl: bool, alt: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if ctrl {
        parts.push("Ctrl".to_string());
    }
    if shift {
        parts.push("Shift".to_string());
    }
    if alt {
        parts.push("Alt".to_string());
    }
    for k in keys {
        let name = key_name(*k).map_or_else(|| format!("{k:?}"), |name| name.to_string());
        parts.push(name);
    }
    parts.join("+")
}

/// Custom button configuration: the name its tile in the drawer shows and the bind's own data — the
/// value the user typed for it and the chord it sends, kept for the actions still to come.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomButton {
    pub label: String,
    pub value: String,
    pub keys: Vec<egui::Key>,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl CustomButton {
    /// The bind as the settings file saves it.
    fn to_json(&self) -> Value {
        json!({
            "label": self.label,
            "value": self.value,
            "keys": self.keys.iter().filter_map(|k| key_name(*k)).collect::<Vec<_>>(),
            "shift": self.shift,
            "ctrl": self.ctrl,
            "alt": self.alt,
        })
    }

    /// The bind a settings file row holds; `None` for a row with no name, no value and no chord it
    /// knows. A row without a name is shown under its chord's label.
    fn from_json(v: &Value) -> Option<Self> {
        let keys: Vec<egui::Key> = v
            .get("keys")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(Value::as_str).filter_map(key_from_name).take(MAX_BIND_KEYS).collect())
            .unwrap_or_default();
        let flag = |name: &str| v.get(name).and_then(Value::as_bool).unwrap_or(false);
        let (shift, ctrl, alt) = (flag("shift"), flag("ctrl"), flag("alt"));
        let text = |name: &str, max: usize| {
            v.get(name).and_then(Value::as_str).unwrap_or("").trim().chars().take(max).collect::<String>()
        };
        let given = text("label", MAX_BIND_LABEL);
        let value = text("value", MAX_BIND_VALUE);
        if given.is_empty() && value.is_empty() && keys.is_empty() && !shift && !ctrl && !alt {
            return None;
        }
        let label = if given.is_empty() { chord_label(&keys, shift, ctrl, alt) } else { given };
        Some(Self { label, value, keys, shift, ctrl, alt })
    }
}

/// The field of a bind the on-screen keyboard types into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ModalField {
    /// The bind's name, shown cut short on its tile.
    #[default]
    Name,
    /// The bind's value: what the bind is to do.
    Value,
}

impl ModalField {
    /// The text of the field.
    fn text(self, state: &mut StylusState) -> &mut String {
        match self {
            ModalField::Name => &mut state.modal_name,
            ModalField::Value => &mut state.modal_value,
        }
    }

    /// The most characters the field holds.
    fn max_chars(self) -> usize {
        match self {
            ModalField::Name => MAX_BIND_LABEL,
            ModalField::Value => MAX_BIND_VALUE,
        }
    }
}

/// State tracking for active stylus contacts, barrel buttons, sticky modifiers, the drawer, its
/// handle and the on-screen keyboard that edits a bind.
#[derive(Default)]
struct StylusState {
    /// Pointer ID currently recognized as active stylus.
    active_stylus_id: Option<i32>,
    /// The touch contact the active stylus makes, as the canvas's touch events name it: its
    /// contacts are the pen's, never a finger's.
    active_stylus_touch: Option<egui::TouchId>,
    /// Whether the barrel/secondary button is held during the current stroke.
    barrel_held: bool,
    /// Pending barrel strokes waiting for egui raw input rewrite.
    pending_barrel: Vec<i32>,
    /// Sticky Shift modifier.
    sticky_shift: bool,
    /// Sticky Alt modifier.
    sticky_alt: bool,
    /// Sticky Ctrl modifier.
    sticky_ctrl: bool,
    /// Sticky Space modifier (for panning/hand tool).
    sticky_space: bool,
    /// Whether the right-side drawer is open.
    drawer_open: bool,
    /// Whether the on-screen keyboard that edits a bind is open.
    show_keyboard_modal: bool,
    /// Custom buttons the user added to the drawer.
    custom_buttons: Vec<CustomButton>,
    /// The custom bind picked in the drawer (`None`: none picked).
    selected_bind: Option<usize>,
    /// The custom bind the keyboard edits (`None`: it makes a new one).
    editing_bind: Option<usize>,
    /// The name typed for the bind on the keyboard (empty: none typed).
    modal_name: String,
    /// The value typed for the bind on the keyboard.
    modal_value: String,
    /// The field the keyboard types into.
    modal_field: ModalField,
    /// Whether the keyboard's shift is on: the letters it types are capitals.
    modal_shift: bool,
    /// Where the handle sits along the right edge, as a fraction of the room it has (`None`: the
    /// middle, where it starts).
    handle_pos: Option<f32>,
    /// The handle is held down and dragged, not tapped.
    handle_dragging: bool,
    /// The handle's press moved it: lifting it makes no tap.
    handle_dragged: bool,
    /// When the handle was last tapped (seconds), for the tap cooldown.
    last_handle_tap: f64,
    /// When a bind was last added, deleted or changed (seconds), for the action cooldown.
    last_bind_action: f64,
    /// Whether the saved drawer state was read from the settings folder (read once).
    loaded: bool,
    /// Pending input events to inject into raw input.
    pending_events: Vec<Event>,
}

impl StylusState {
    /// Pick custom bind `index` in the drawer (`None` for an index past the last).
    fn select_bind(&mut self, index: usize) {
        self.selected_bind = (index < self.custom_buttons.len()).then_some(index);
    }

    /// Put `button` in place of custom bind `index`, or add it at the end when `index` names none
    /// (a bind deleted meanwhile) and the drawer has room; returns the bind's index.
    fn save_bind(&mut self, index: Option<usize>, button: CustomButton) -> Option<usize> {
        if let Some(i) = index
            && let Some(slot) = self.custom_buttons.get_mut(i)
        {
            *slot = button;
            return Some(i);
        }
        if self.custom_buttons.len() >= MAX_BINDS {
            return None;
        }
        self.custom_buttons.push(button);
        Some(self.custom_buttons.len().saturating_sub(1))
    }

    /// Delete custom bind `index`; returns whether there was one. The picked bind is cleared, and the
    /// keyboard editing a bind closes, as its bind may be the one gone.
    fn delete_bind(&mut self, index: usize) -> bool {
        if index >= self.custom_buttons.len() {
            return false;
        }
        self.custom_buttons.remove(index);
        self.selected_bind = None;
        if self.editing_bind.is_some() {
            self.close_modal();
        }
        true
    }

    /// Open the keyboard for a new bind: no name, no value.
    fn open_new_bind_modal(&mut self) {
        self.close_modal();
        self.show_keyboard_modal = true;
    }

    /// Open the keyboard on custom bind `index`, its name and value picked.
    fn open_edit_bind_modal(&mut self, index: usize) {
        let Some(bind) = self.custom_buttons.get(index).cloned() else { return };
        self.close_modal();
        self.editing_bind = Some(index);
        self.selected_bind = Some(index);
        self.modal_name = bind.label;
        self.modal_value = bind.value;
        self.show_keyboard_modal = true;
    }

    /// Close the keyboard and forget what was typed in it.
    fn close_modal(&mut self) {
        self.show_keyboard_modal = false;
        self.editing_bind = None;
        self.modal_name.clear();
        self.modal_value.clear();
        self.modal_field = ModalField::Name;
        self.modal_shift = false;
    }

    /// Apply the keyboard: put the name and the value into the bind it edits, or add a new bind at
    /// the end of the drawer's list; a bind with neither a name nor a value makes nothing. The
    /// keyboard closes either way. Returns whether the binds changed.
    fn confirm_modal(&mut self) -> bool {
        let name = self.modal_name.trim().chars().take(MAX_BIND_LABEL).collect::<String>();
        let value = self.modal_value.trim().chars().take(MAX_BIND_VALUE).collect::<String>();
        let mut changed = false;
        if !name.is_empty() || !value.is_empty() {
            // The chord a bind already had stays with it: the keyboard edits its name and its value.
            let (keys, shift, ctrl, alt) = match self.editing_bind.and_then(|i| self.custom_buttons.get(i)) {
                Some(old) => (old.keys.clone(), old.shift, old.ctrl, old.alt),
                None => (Vec::new(), false, false, false),
            };
            let label = if name.is_empty() { value.clone() } else { name };
            let button = CustomButton { label, value, keys, shift, ctrl, alt };
            if let Some(at) = self.save_bind(self.editing_bind, button) {
                self.selected_bind = Some(at);
                changed = true;
            }
        }
        self.close_modal();
        changed
    }
}

thread_local! {
    static STYLUS_STATE: RefCell<StylusState> = RefCell::new(StylusState::default());
    /// The touch contacts of the current gesture the shell has seen.
    static ACTIVE_TOUCHES: RefCell<Vec<egui::TouchId>> = const { RefCell::new(Vec::new()) };
}

/// Keep [`touch::source`] in step with the shell's pointer events: a touch contact is a finger,
/// pointer events with no finger down are a mouse or a pen (a pen already reported stays a pen).
/// The stylus's own contacts stay the pen's, and a palm contact (measured palm-sized, reported by
/// the shell, or the writing hand's while the pen touches the screen) never becomes a finger.
fn sync_pointer_source(raw: &egui::RawInput) {
    for ev in &raw.events {
        match ev {
            Event::Touch { id, phase, .. } => {
                ACTIVE_TOUCHES.with(|t| {
                    let mut t = t.borrow_mut();
                    match phase {
                        egui::TouchPhase::Start => {
                            if !t.contains(id) {
                                t.push(*id);
                            }
                        }
                        egui::TouchPhase::End | egui::TouchPhase::Cancel => t.retain(|x| x != id),
                        egui::TouchPhase::Move => {}
                    }
                });
                // The pen's own contact: it is the pen, wherever the tap is.
                if STYLUS_STATE.with(|s| s.borrow().active_stylus_touch == Some(*id)) {
                    touch::set_source(Source::Pen);
                    continue;
                }
                // A palm is no finger: it never drives the canvas as touch.
                if touch::is_palm(*id) {
                    continue;
                }
                if matches!(phase, egui::TouchPhase::Start | egui::TouchPhase::Move) {
                    touch::set_source(Source::Finger);
                } else if ACTIVE_TOUCHES.with(|t| t.borrow().is_empty()) && touch::source() != Source::Pen {
                    touch::set_source(Source::Mouse);
                }
            }
            Event::PointerButton { .. } | Event::PointerMoved(_) => {
                if ACTIVE_TOUCHES.with(|t| t.borrow().is_empty()) && !touch::pen_contact() && touch::source() != Source::Pen {
                    touch::set_source(Source::Mouse);
                }
            }
            _ => {}
        }
    }
}

/// The drawer's settings file: [`STORE_FILE`] beside `ui.json` in the settings folder (`prefs`), and
/// `None` in a run without preferences (`VECTORCRAFT_NO_PREFS`), which keeps nothing.
fn store_path() -> Option<std::path::PathBuf> {
    if !prefs::prefs_enabled() {
        return None;
    }
    Some(prefs::prefs_path()?.parent()?.join(STORE_FILE))
}

/// The drawer's state as its settings file keeps it: whether the drawer is open, where its handle
/// sits along the right edge and its binds.
fn state_to_json(state: &StylusState) -> Value {
    json!({
        "version": 1,
        "drawer_open": state.drawer_open,
        "handle_y": state.handle_pos,
        "binds": state.custom_buttons.iter().map(CustomButton::to_json).collect::<Vec<_>>(),
    })
}

/// The drawer's state a settings file's JSON holds: whether the drawer is open (`false` when the
/// row is missing), where its handle sits (`None` when the row is missing or no number) and its
/// binds (at most [`MAX_BINDS`], rows that hold nothing skipped).
fn state_from_json(v: &Value) -> (bool, Option<f32>, Vec<CustomButton>) {
    let open = v.get("drawer_open").and_then(Value::as_bool).unwrap_or(false);
    let handle = v.get("handle_y").and_then(Value::as_f64).filter(|y| y.is_finite()).map(|y| y as f32);
    let binds: Vec<CustomButton> = v
        .get("binds")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(CustomButton::from_json).take(MAX_BINDS).collect())
        .unwrap_or_default();
    (open, handle, binds)
}

/// Read the drawer's saved state into `state`, once: the drawer, the handle's place and the binds the
/// last session left come back instead of the defaults, and the defaults are never written over them.
fn load_state(state: &mut StylusState) {
    if state.loaded {
        return;
    }
    state.loaded = true;
    let Some(path) = store_path() else { return };
    let Ok(bytes) = std::fs::read(&path) else { return };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        log::warn!("stylus drawer: {} is not readable JSON; keeping the defaults", path.display());
        return;
    };
    let (open, handle, binds) = state_from_json(&v);
    state.drawer_open = open;
    state.handle_pos = handle;
    state.custom_buttons = binds;
}

/// Write the drawer's state to its settings file atomically (`fileio::write_atomic`), so the app
/// being killed while it writes leaves the file it had. A write that fails is logged and the drawer
/// keeps working for the session.
fn save_state(state: &StylusState) {
    let Some(path) = store_path() else { return };
    let Ok(bytes) = serde_json::to_vec_pretty(&state_to_json(state)) else { return };
    if let Some(dir) = path.parent() {
        // A folder that can't be made makes the write below fail and say so.
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = fileio::write_atomic(&path, &bytes) {
        log::warn!("stylus drawer: could not save {}: {e}", path.display());
    }
}

/// Write the drawer's state to its settings file now: the app calls it when it quits, so what
/// changed since the last save is kept. Nothing is written when the drawer was never shown.
pub fn save_state_on_exit() {
    STYLUS_STATE.with(|state| {
        let s = state.borrow();
        if s.loaded {
            save_state(&s);
        }
    });
}

/// Computes the [`PenPose`] from Android tilt and orientation radians.
///
/// In Android:
/// - `tilt_radians`: angle between stylus and screen normal (0 rad = 90° upright, PI/2 = flat).
/// - `orientation_radians`: clockwise projection angle (-PI to PI, where 0 points up).
pub fn compute_pen_pose(tilt_radians: f32, orientation_radians: f32) -> PenPose {
    if !tilt_radians.is_finite() || !orientation_radians.is_finite() {
        return PenPose::default();
    }

    // A tiny tilt (< 1 degree) is treated as upright (no tilt recorded).
    let tilt_deg = (tilt_radians * 180.0 / PI).clamp(0.0, 90.0);
    let tilt = if tilt_deg > 1.0 {
        // Project onto X and Y screen axes:
        let sin_tilt = tilt_radians.sin();
        let tilt_x = (sin_tilt * orientation_radians.sin() * 180.0 / PI).clamp(-90.0, 90.0);
        let tilt_y = (-sin_tilt * orientation_radians.cos() * 180.0 / PI).clamp(-90.0, 90.0);
        Some([tilt_x, tilt_y])
    } else {
        None
    };

    // Rotation clockwise: convert -PI..PI to 0..360°.
    let rotation_deg = ((-orientation_radians * 180.0 / PI).rem_euclid(360.0) + 360.0).rem_euclid(360.0);
    let rotation = (tilt.is_some() || rotation_deg != 0.0).then_some(rotation_deg);

    PenPose { tilt, rotation }.sanitized()
}

/// Process a single Android pointer sample and return the corresponding PenSample and input source.
///
/// Returns `(Option<PenSample>, Option<Source>, bool /* is_barrel_pressed */)`.
pub fn process_pointer_sample(sample: &AndroidPointerSample) -> (Option<PenSample>, Option<Source>, bool) {
    if sample.is_touch() {
        // A finger touch: it is a finger and never a pen or a mouse, so Block finger for tools
        // and objects reaches it (palm rejection keeps a palm away from the canvas before this).
        return (None, Some(Source::Finger), false);
    }

    if !sample.is_pen() {
        // Unknown or plain mouse
        return (None, Some(Source::Mouse), false);
    }

    // It is a stylus (Huawei M-Pencil, S-Pen, etc.)
    let is_hover = matches!(sample.action, ACTION_HOVER_MOVE | ACTION_HOVER_ENTER | ACTION_HOVER_EXIT);
    let is_up = matches!(sample.action, ACTION_UP | ACTION_CANCEL);

    let eraser_by_tool = sample.tool_type == TOOL_TYPE_ERASER;
    let eraser_by_button = (sample.button_state & (BUTTON_STYLUS_PRIMARY | BUTTON_SECONDARY)) != 0;
    let eraser = eraser_by_tool || eraser_by_button;

    let raw_pressure = if is_hover || is_up {
        0.0
    } else if sample.pressure.is_finite() && sample.pressure > 0.0 {
        sample.pressure.clamp(0.0, 1.0)
    } else if matches!(sample.action, ACTION_DOWN | ACTION_MOVE) {
        // A down/move event from a pen that reports 0 pressure is pressed with full force
        1.0
    } else {
        0.0
    };

    let pose = compute_pen_pose(sample.tilt_radians, sample.orientation_radians);
    let pen_sample = PenSample { pressure: raw_pressure, eraser, pose };
    let barrel_pressed = (sample.button_state & (BUTTON_STYLUS_PRIMARY | BUTTON_SECONDARY)) != 0;

    (Some(pen_sample), Some(Source::Pen), barrel_pressed)
}

/// Handle an incoming batch of historical and current pointer samples from an Android MotionEvent.
pub fn handle_motion_sample(sample: &AndroidPointerSample) {
    let (pen_opt, source_opt, barrel) = process_pointer_sample(sample);
    let touch_id = egui::TouchId::from(sample.pointer_id.max(0) as u64);

    // Palm rejection: the contact patch of a touch contact (AXIS_TOUCH_MAJOR/MINOR, already in
    // screen points) tells a palm or the side of a hand from a fingertip. A palm-sized contact is
    // rejected for as long as it stays down: it draws, clicks and taps nothing. The patch is
    // reported before the source, so a palm is never taken for a finger first.
    if !sample.is_pen() && !sample.is_mouse() && sample.touch_major > 0.0 {
        touch::report_contact_patch(touch_id, sample.touch_major, sample.touch_minor);
    }

    if let Some(source) = source_opt {
        // A palm-sized contact, or any finger while the pen touches the screen, is the writing
        // hand's, not a finger: it never becomes the pointer's source.
        let palm = !sample.is_pen() && (touch::patch_is_palm((sample.touch_major, sample.touch_minor)) || touch::pen_contact());
        if !(palm && source == Source::Finger) {
            touch::set_source(source);
        }
    }

    if let Some(pen) = pen_opt {
        // While the pen touches the screen, every finger contact is the writing hand's: it draws
        // and clicks nothing, taps no undo or redo, and never ends the pen's stroke.
        touch::set_pen_contact(!matches!(sample.action, ACTION_UP | ACTION_CANCEL | ACTION_HOVER_MOVE | ACTION_HOVER_ENTER | ACTION_HOVER_EXIT));
        let feed = start();
        if sample.action == ACTION_MOVE && pen.pressure > 0.0 {
            feed.set_move(pen);
        } else {
            feed.set_sample(Some(pen));
        }

        STYLUS_STATE.with(|state| {
            let mut s = state.borrow_mut();
            if sample.action == ACTION_DOWN {
                s.active_stylus_id = Some(sample.pointer_id);
                s.active_stylus_touch = Some(touch_id);
                s.barrel_held = barrel;
                if barrel {
                    s.pending_barrel.push(sample.pointer_id);
                }
            } else if matches!(sample.action, ACTION_UP | ACTION_CANCEL) {
                if s.active_stylus_id == Some(sample.pointer_id) {
                    s.active_stylus_id = None;
                    s.active_stylus_touch = None;
                    s.barrel_held = false;
                }
                s.pending_barrel.retain(|id| *id != sample.pointer_id);
                // Auto-reset sticky modifiers after stylus lifts from screen so they don't stick
                s.sticky_shift = false;
                s.sticky_alt = false;
                s.sticky_ctrl = false;
                s.sticky_space = false;
                s.pending_events.push(Event::ModifiersChanged(egui::Modifiers::NONE));

            } else if sample.action == ACTION_MOVE && barrel {
                s.barrel_held = true;
            }
        });
    } else {
        if matches!(sample.action, ACTION_UP | ACTION_CANCEL) {
            // The contact lifted: its measured patch is forgotten (a contact id is reused).
            touch::contact_ended(touch_id);
        }
        if sample.is_mouse() {
            // Plain mouse moved: clear pen feed
            start().set(None);
        }
    }
}

/// Where the handle sits along the right edge, as a fraction of the room it has between the
/// screen's top and bottom margins: the middle until it is moved.
fn handle_fraction(state: &StylusState) -> f32 {
    state.handle_pos.unwrap_or(0.5).clamp(0.0, 1.0)
}

/// The name a bind's tile shows: at most [`TILE_CHARS`] characters, the last of them `…` when the
/// name is longer than a tile shows.
fn tile_label(label: &str) -> String {
    let mut chars = label.chars();
    let head: String = chars.by_ref().take(TILE_CHARS).collect();
    if chars.next().is_some() {
        head.chars().take(TILE_CHARS.saturating_sub(1)).chain(std::iter::once('…')).collect()
    } else {
        head
    }
}

/// Type `ch` into the field the on-screen keyboard edits, up to the field's length.
fn type_char(state: &mut StylusState, ch: char) {
    let field = state.modal_field;
    let text = field.text(state);
    if text.chars().count() < field.max_chars() {
        text.push(ch);
    }
}

/// Take the last character of the field the on-screen keyboard edits away.
fn backspace(state: &mut StylusState) {
    let field = state.modal_field;
    field.text(state).pop();
}

/// How a button of the overlay is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnStyle {
    /// A plain button: the panel's fill with a secondary outline.
    Plain,
    /// A toggle that is on (the shift of the keyboard): the primary accent marks it.
    Lit,
    /// The bind the list picked: the picked fill with the primary accent's outline.
    Picked,
    /// The primary action (Done, Add): the primary accent's fill.
    Primary,
}

/// A compact button of the overlay: `label` centred in a rounded rectangle `size` points wide. The
/// primary accent fills a primary action and outlines a picked or lit one, and the hover accent
/// outlines the button under the pointer. A blocked finger presses none of them.
fn overlay_button(ui: &mut egui::Ui, label: &str, size: egui::Vec2, style: BtnStyle, blocked: bool) -> bool {
    let sense = if blocked { egui::Sense::hover() } else { egui::Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let over = !blocked && resp.hovered();
    let accent = matches!(style, BtnStyle::Primary | BtnStyle::Picked | BtnStyle::Lit);
    let fill = match style {
        BtnStyle::Primary => palette::PRIMARY,
        BtnStyle::Picked => palette::SELECTED,
        BtnStyle::Plain | BtnStyle::Lit => palette::PANEL,
    };
    let outline = if over {
        palette::ACCENT
    } else if accent {
        palette::PRIMARY
    } else {
        palette::SURFACE
    };
    let ink = if over {
        palette::ACCENT
    } else if matches!(style, BtnStyle::Lit | BtnStyle::Picked) {
        palette::PRIMARY
    } else {
        palette::TEXT
    };
    let radius = egui::CornerRadius::same(3);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, egui::Stroke::new(1.0, outline), egui::StrokeKind::Inside);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), ink);
    resp.clicked() && !blocked
}

/// A one-pixel divider across the overlay in the secondary surface colour.
fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, palette::SURFACE);
}

/// The overlay's frame: the panel colour, a secondary outline, rounded corners and a light shadow.
fn overlay_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(palette::PANEL)
        .stroke(egui::Stroke::new(1.0, palette::SURFACE))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6))
        .shadow(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: egui::Color32::from_black_alpha(90) })
}

/// A field of the keyboard: its caption on the left and the text it holds on the right, with a caret
/// while the keyboard types into it. Tapping it types into it from then on.
fn field_row(ui: &mut egui::Ui, caption: &str, text: &str, focused: bool, blocked: bool) -> bool {
    let sense = if blocked { egui::Sense::hover() } else { egui::Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), sense);
    let radius = egui::CornerRadius::same(3);
    let outline = egui::Stroke::new(1.0, if focused { palette::PRIMARY } else { palette::SURFACE });
    let painter = ui.painter();
    painter.rect_filled(rect, radius, palette::PANEL);
    painter.rect_stroke(rect, radius, outline, egui::StrokeKind::Inside);
    let font = egui::FontId::proportional(11.0);
    painter.text(rect.left_center() + egui::vec2(4.0, 0.0), egui::Align2::LEFT_CENTER, caption, font.clone(), palette::TEXT);
    let shown = if focused { format!("{text}|") } else { text.to_string() };
    let at = rect.right_center() - egui::vec2(4.0, 0.0);
    painter.with_clip_rect(rect.shrink(1.0)).text(at, egui::Align2::RIGHT_CENTER, shown, font, palette::TEXT);
    resp.clicked() && !blocked
}

/// The letter keys of the keyboard: QWERTY in three rows, with shift at the start of the last one
/// and backspace at its end.
fn letter_keys(ui: &mut egui::Ui, state: &mut StylusState, blocked: bool) {
    const ROWS: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
    for (i, row) in ROWS.iter().enumerate() {
        let last = i == 2;
        ui.horizontal(|ui| {
            let shift = if state.modal_shift { BtnStyle::Lit } else { BtnStyle::Plain };
            if last && overlay_button(ui, "⇧", egui::vec2(KEY_W, KEY_H), shift, blocked) {
                state.modal_shift = !state.modal_shift;
            }
            for c in row.chars() {
                let c = if state.modal_shift { c } else { c.to_ascii_lowercase() };
                if overlay_button(ui, &c.to_string(), egui::vec2(KEY_W, KEY_H), BtnStyle::Plain, blocked) {
                    type_char(state, c);
                }
            }
            if last && overlay_button(ui, "⌫", egui::vec2(KEY_W * 1.6, KEY_H), BtnStyle::Plain, blocked) {
                backspace(state);
            }
        });
    }
}

/// The digit keys of the keyboard, 1 to 9 and then 0.
fn digit_keys(ui: &mut egui::Ui, state: &mut StylusState, blocked: bool) {
    ui.horizontal(|ui| {
        for c in "1234567890".chars() {
            if overlay_button(ui, &c.to_string(), egui::vec2(KEY_W, KEY_H), BtnStyle::Plain, blocked) {
                type_char(state, c);
            }
        }
    });
}

/// The on-screen keyboard that edits the bind the drawer picked: the app's own full QWERTY keyboard
/// (letters, digits, space, backspace, enter and shift), never the system's IME. Done saves the bind
/// at once and closes the keyboard; Cancel closes it and leaves the bind as it was.
fn show_keyboard_modal(ctx: &egui::Context, blocked: bool) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        if !s.show_keyboard_modal {
            return;
        }
        let now = ctx.input(|i| i.time);
        let title = if s.editing_bind.is_some() { t("Edit Bind") } else { t("New Bind") };
        let (mut done, mut cancel) = (false, false);
        let empty = s.modal_name.trim().is_empty() && s.modal_value.trim().is_empty();
        egui::Window::new(title)
            .id(egui::Id::unique("stylus_keyboard"))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .movable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .frame(overlay_frame())
            .show(ctx, |ui| {
                ui.set_width(KEYBOARD_W);
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                ui.label(egui::RichText::new(title).size(12.0).strong().color(palette::TEXT));
                let on_name = s.modal_field == ModalField::Name;
                if field_row(ui, t("Name:"), &s.modal_name, on_name, blocked) {
                    s.modal_field = ModalField::Name;
                }
                if field_row(ui, t("Value"), &s.modal_value, !on_name, blocked) {
                    s.modal_field = ModalField::Value;
                }
                ui.add_space(2.0);
                letter_keys(ui, &mut s, blocked);
                digit_keys(ui, &mut s, blocked);
                ui.horizontal(|ui| {
                    if overlay_button(ui, t("Space"), egui::vec2(KEY_W * 6.0, KEY_H), BtnStyle::Plain, blocked) {
                        type_char(&mut s, ' ');
                    }
                    // Enter confirms the bind, as Done does.
                    if overlay_button(ui, "⏎", egui::vec2(KEY_W * 2.0, KEY_H), BtnStyle::Plain, blocked) {
                        done = true;
                    }
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let cancel_w = KEY_W * 4.0;
                    if overlay_button(ui, t("Cancel"), egui::vec2(cancel_w, KEY_H + 2.0), BtnStyle::Plain, blocked) {
                        cancel = true;
                    }
                    let done_w = KEYBOARD_W - cancel_w - 2.0;
                    if overlay_button(ui, t("Done"), egui::vec2(done_w, KEY_H + 2.0), BtnStyle::Primary, blocked || empty) {
                        done = true;
                    }
                });
            });
        if done && s.confirm_modal() {
            s.last_bind_action = now;
            save_state(&s);
        } else if cancel {
            s.close_modal();
        }
    });
}

/// What the drawer's controls asked for this frame.
#[derive(Default)]
struct DrawerActions {
    add: bool,
    pick: Option<usize>,
    edit: Option<usize>,
    delete: Option<usize>,
}

/// The drawer: a compact panel against the right edge listing the binds the user made — each a tile
/// with its name cut to [`TILE_CHARS`] characters and its edit and delete controls beside it — and
/// an Add button under them. Tapping a tile picks its bind.
fn show_drawer(ctx: &egui::Context, blocked: bool) {
    let (binds, selected) = STYLUS_STATE.with(|state| {
        let s = state.borrow();
        (s.custom_buttons.clone(), s.selected_bind)
    });
    let mut actions = DrawerActions::default();
    egui::Window::new(t("Custom Binds"))
        .id(egui::Id::unique("stylus_drawer"))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .movable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(-(HANDLE_W + 6.0), 0.0))
        .frame(overlay_frame())
        .show(ctx, |ui| {
            ui.set_width(DRAWER_W);
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            ui.label(egui::RichText::new(t("Custom Binds")).size(12.0).strong().color(palette::TEXT));
            divider(ui);
            if binds.is_empty() {
                ui.label(egui::RichText::new(t("No Binds")).size(11.0).color(palette::TEXT));
            }
            for (i, bind) in binds.iter().enumerate() {
                let style = if selected == Some(i) { BtnStyle::Picked } else { BtnStyle::Plain };
                ui.horizontal(|ui| {
                    if overlay_button(ui, &tile_label(&bind.label), egui::vec2(TILE_W, ROW_H), style, blocked) {
                        actions.pick = Some(i);
                    }
                    if overlay_button(ui, "✎", egui::vec2(CONTROL_W, ROW_H), BtnStyle::Plain, blocked) {
                        actions.edit = Some(i);
                    }
                    if overlay_button(ui, "✕", egui::vec2(CONTROL_W, ROW_H), BtnStyle::Plain, blocked) {
                        actions.delete = Some(i);
                    }
                });
            }
            divider(ui);
            let add_w = ui.available_width();
            if overlay_button(ui, &format!("+ {}", t("Add")), egui::vec2(add_w, ROW_H), BtnStyle::Primary, blocked) {
                actions.add = true;
            }
        });
    apply_drawer_actions(ctx, &actions);
}

/// Do what the drawer's controls asked for, once per action cooldown: a tap that lands twice on a
/// control does it once. Every change of the binds is saved at once.
fn apply_drawer_actions(ctx: &egui::Context, actions: &DrawerActions) {
    let now = ctx.input(|i| i.time);
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        if now - s.last_bind_action < ACTION_COOLDOWN {
            return;
        }
        if let Some(i) = actions.pick {
            s.last_bind_action = now;
            s.select_bind(i);
        } else if actions.add {
            s.last_bind_action = now;
            s.open_new_bind_modal();
        } else if let Some(i) = actions.edit {
            s.last_bind_action = now;
            s.open_edit_bind_modal(i);
        } else if let Some(i) = actions.delete {
            s.last_bind_action = now;
            if s.delete_bind(i) {
                save_state(&s);
            }
        }
    });
}

/// The handle against the right edge: a short tap opens or closes the drawer, and a long press turns
/// the handle into one dragged up and down the edge. Its place is kept for the next start.
fn show_handle(ctx: &egui::Context, blocked: bool) {
    let screen = ctx.content_rect();
    let top = screen.top() + HANDLE_MARGIN;
    let span = ((screen.bottom() - HANDLE_MARGIN) - top).max(1.0);
    let (fraction, open) = STYLUS_STATE.with(|state| {
        let s = state.borrow();
        (handle_fraction(&s), s.drawer_open)
    });
    let corner = egui::pos2(screen.right() - HANDLE_W, top + fraction * span - HANDLE_H * 0.5);
    egui::Area::new(egui::Id::unique("stylus_handle")).order(egui::Order::Foreground).fixed_pos(corner).show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(HANDLE_W, HANDLE_H), egui::Sense::click_and_drag());
        paint_handle(ui, rect, &resp, open, blocked);
        handle_press(ui, &resp, top, span, blocked);
    });
}

/// Paint the handle: the panel's fill with a secondary outline, rounded on its left side, and the
/// arrow that shows whether the drawer is closed (`◀`) or open (`▶`).
fn paint_handle(ui: &egui::Ui, rect: egui::Rect, resp: &egui::Response, open: bool, blocked: bool) {
    let corners = egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 };
    let over = !blocked && (resp.hovered() || resp.is_pointer_button_down_on());
    let fill = if over { palette::SELECTED } else { palette::PANEL };
    let ink = if over { palette::ACCENT } else { palette::TEXT };
    let arrow = if open { "▶" } else { "◀" };
    let painter = ui.painter();
    painter.rect_filled(rect, corners, fill);
    painter.rect_stroke(rect, corners, egui::Stroke::new(1.0, palette::SURFACE), egui::StrokeKind::Inside);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, arrow, egui::FontId::monospace(11.0), ink);
}

/// Read the handle's press: held past [`HANDLE_LONG_PRESS`] it drags the handle up and down the edge,
/// and a shorter press that never moved opens or closes the drawer (once per [`TAP_COOLDOWN`]). A
/// drag ends with the handle where it was put, saved at once.
fn handle_press(ui: &egui::Ui, resp: &egui::Response, top: f32, span: f32, blocked: bool) {
    let (now, held) = ui.input(|i| (i.time, i.pointer.press_start_time().map_or(0.0, |start| i.time - start)));
    let down = !blocked && resp.is_pointer_button_down_on();
    let pointer_y = ui.input(|i| i.pointer.latest_pos()).map_or(f32::NAN, |p| p.y);
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        let mut save = false;
        if down {
            if held >= HANDLE_LONG_PRESS {
                s.handle_dragging = true;
            }
            if s.handle_dragging {
                if pointer_y.is_finite() {
                    s.handle_pos = Some(((pointer_y - top) / span).clamp(0.0, 1.0));
                }
                s.handle_dragged = true;
            } else {
                // egui draws only on input: ask for the frame where the press turns into a drag.
                ui.ctx().request_repaint_after_secs((HANDLE_LONG_PRESS - held).max(0.0) as f32);
            }
        }
        if resp.clicked() && !blocked {
            if s.handle_dragged {
                // The press placed the handle: it makes no tap of it.
                s.handle_dragged = false;
                s.last_handle_tap = now;
            } else if now - s.last_handle_tap >= TAP_COOLDOWN {
                s.last_handle_tap = now;
                s.drawer_open = !s.drawer_open;
                save = true;
            }
        }
        if !down && s.handle_dragging {
            // The drag ended: the handle keeps its new place for the next start.
            s.handle_dragging = false;
            s.handle_dragged = false;
            s.last_handle_tap = now;
            save = true;
        }
        if save {
            save_state(&s);
        }
    });
}

/// Renders the Android overlay: the handle against the right edge and, when it is open, the drawer
/// with the binds the user made. Its open state, the handle's place and the binds are kept in the
/// settings folder and come back at the next start.
pub fn show_stylus_drawer(ctx: &egui::Context, block_finger: bool) {
    // The saved state is read before anything is drawn or changed, so the defaults never overwrite it.
    STYLUS_STATE.with(|state| load_state(&mut state.borrow_mut()));
    let blocked = touch::finger_blocked_with(block_finger);
    show_keyboard_modal(ctx, blocked);
    super::host_services::render_android_browser(ctx);
    show_handle(ctx, blocked);
    if STYLUS_STATE.with(|state| state.borrow().drawer_open) {
        show_drawer(ctx, blocked);
    }
}

/// Compatibility alias for show_stylus_drawer
pub fn show_floating_modifiers(ctx: &egui::Context, block_finger: bool) {
    show_stylus_drawer(ctx, block_finger);
}

/// Rewrites pointer contact buttons when the stylus barrel button is pressed,
/// and injects sticky modifiers and pending actions/events.
pub fn raw_input_hook(raw: &mut egui::RawInput) {
    sync_pointer_source(raw);
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        let modifiers = egui::Modifiers {
            shift: s.sticky_shift,
            alt: s.sticky_alt,
            ctrl: s.sticky_ctrl,
            command: s.sticky_ctrl,
            mac_cmd: false,
        };

        raw.events.push(Event::ModifiersChanged(modifiers));

        if s.sticky_space {
            raw.events.push(Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
        }

        for ev in s.pending_events.drain(..) {
            raw.events.push(ev);
        }

        raw.events.push(Event::ModifiersChanged(modifiers));

        if s.pending_barrel.is_empty() {
            return;
        }

        for ev in &mut raw.events {
            if let Event::PointerButton { button, pressed, .. } = ev {
                if *button == PointerButton::Primary && *pressed && s.barrel_held {
                    *button = PointerButton::Secondary;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stylus_pressure_clamping_and_normalization() {
        let mut sample = AndroidPointerSample {
            tool_type: TOOL_TYPE_STYLUS,
            action: ACTION_MOVE,
            pressure: 0.5,
            ..Default::default()
        };
        let (pen, source, barrel) = process_pointer_sample(&sample);
        assert_eq!(source, Some(Source::Pen));
        assert!(!barrel);
        assert_eq!(pen.map(|p| p.pressure), Some(0.5));

        // Clamping upper bound
        sample.pressure = 2.5;
        let (pen, _, _) = process_pointer_sample(&sample);
        assert_eq!(pen.map(|p| p.pressure), Some(1.0));

        // Hover has 0 pressure
        sample.action = ACTION_HOVER_MOVE;
        sample.pressure = 0.8;
        let (pen, _, _) = process_pointer_sample(&sample);
        assert_eq!(pen.map(|p| p.pressure), Some(0.0));

        // Lift has 0 pressure
        sample.action = ACTION_UP;
        let (pen, _, _) = process_pointer_sample(&sample);
        assert_eq!(pen.map(|p| p.pressure), Some(0.0));
    }

    #[test]
    fn test_eraser_tool_type_and_button() {
        // Eraser by tool type
        let eraser_sample = AndroidPointerSample {
            tool_type: TOOL_TYPE_ERASER,
            action: ACTION_MOVE,
            pressure: 0.6,
            ..Default::default()
        };
        let (pen, _, _) = process_pointer_sample(&eraser_sample);
        assert!(pen.is_some_and(|p| p.eraser), "TOOL_TYPE_ERASER must set eraser flag");

        // Tip with barrel / stylus primary button
        let button_sample = AndroidPointerSample {
            tool_type: TOOL_TYPE_STYLUS,
            action: ACTION_MOVE,
            pressure: 0.6,
            button_state: BUTTON_STYLUS_PRIMARY,
            ..Default::default()
        };
        let (pen, _, barrel) = process_pointer_sample(&button_sample);
        assert!(barrel, "Stylus primary button must report barrel pressed");
        assert!(pen.is_some_and(|p| p.eraser), "Barrel button acts as eraser tool toggle");
    }

    #[test]
    fn test_finger_and_mouse_differentiation() {
        let finger_sample = AndroidPointerSample {
            tool_type: TOOL_TYPE_FINGER,
            action: ACTION_DOWN,
            pressure: 1.0,
            ..Default::default()
        };
        let (pen, source, _) = process_pointer_sample(&finger_sample);
        assert_eq!(pen, None);
        assert_eq!(source, Some(Source::Finger));

        let mouse_sample = AndroidPointerSample {
            tool_type: TOOL_TYPE_MOUSE,
            action: ACTION_MOVE,
            ..Default::default()
        };
        let (pen, source, _) = process_pointer_sample(&mouse_sample);
        assert_eq!(pen, None);
        assert_eq!(source, Some(Source::Mouse));
    }

    #[test]
    fn test_pen_pose_conversion_from_radians() {
        // Upright pen (tilt = 0)
        let pose = compute_pen_pose(0.0, 0.0);
        assert_eq!(pose.tilt, None, "Upright pen has no tilt degrees");

        // Tilted 45 degrees along X axis (orientation = PI/2)
        let pose = compute_pen_pose(PI / 4.0, PI / 2.0);
        assert!(pose.tilt.is_some());
        if let Some([tx, ty]) = pose.tilt {
            assert!((tx - 45.0).abs() < 1.0, "Expected ~45 deg tilt on X, got {tx}");
            assert!(ty.abs() < 1.0, "Expected ~0 deg tilt on Y, got {ty}");
        }

        // Non-finite values sanitization
        let nan_pose = compute_pen_pose(f32::NAN, f32::INFINITY);
        assert_eq!(nan_pose, PenPose::default());
    }

    #[test]
    fn test_raw_input_hook_rewrites_barrel_click() {
        STYLUS_STATE.with(|state| {
            let mut s = state.borrow_mut();
            s.pending_barrel.push(1);
            s.barrel_held = true;
        });

        let mut raw = egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::Pos2::new(100.0, 100.0),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        };

        raw_input_hook(&mut raw);

        if let Some(Event::PointerButton { button, .. }) = raw.events.first() {
            assert_eq!(*button, PointerButton::Secondary, "Barrel button rewrote Primary to Secondary");
        } else {
            panic!("Expected event");
        }

        // Clean up
        STYLUS_STATE.with(|state| {
            let mut s = state.borrow_mut();
            s.pending_barrel.clear();
            s.barrel_held = false;
        });
    }

    #[test]
    fn test_tile_label_shows_five_characters_at_most() {
        assert_eq!(tile_label(""), "");
        assert_eq!(tile_label("Pen"), "Pen");
        assert_eq!(tile_label("12345"), "12345");
        assert_eq!(tile_label("123456"), "1234…");
        assert_eq!(tile_label("Undo everything"), "Undo…");
    }

    #[test]
    fn test_drawer_state_round_trip_keeps_binds_and_handle() {
        let state = StylusState {
            drawer_open: true,
            handle_pos: Some(0.25),
            custom_buttons: vec![CustomButton {
                label: "Undo".to_string(),
                value: "ctrl+z".to_string(),
                keys: vec![egui::Key::Z],
                shift: false,
                ctrl: true,
                alt: false,
            }],
            ..Default::default()
        };
        let saved = state_to_json(&state);
        let (open, handle, binds) = state_from_json(&saved);
        assert!(open, "the open drawer comes back open");
        assert_eq!(handle, Some(0.25), "the handle comes back where it was put");
        assert_eq!(binds.len(), 1);
        assert_eq!(binds.first().map(|b| b.label.as_str()), Some("Undo"));
        assert_eq!(binds.first().map(|b| b.value.as_str()), Some("ctrl+z"));
        assert_eq!(binds.first().map(|b| b.keys.clone()), Some(vec![egui::Key::Z]));
        assert!(binds.first().is_some_and(|b| b.ctrl && !b.shift && !b.alt));
    }

    #[test]
    fn test_bind_without_a_chord_is_read_and_an_empty_row_is_not() {
        let named = CustomButton::from_json(&json!({ "label": "Zoom", "value": "z" }));
        assert_eq!(named.as_ref().map(|b| b.label.as_str()), Some("Zoom"));
        assert_eq!(named.as_ref().map(|b| b.value.as_str()), Some("z"));
        assert!(CustomButton::from_json(&json!({ "keys": [], "shift": false })).is_none());
        assert!(CustomButton::from_json(&json!({ "label": "  ", "value": "" })).is_none());
    }

    #[test]
    fn test_keyboard_types_into_the_picked_field() {
        let mut state = StylusState { modal_field: ModalField::Value, ..Default::default() };
        type_char(&mut state, 'A');
        type_char(&mut state, 'b');
        backspace(&mut state);
        assert_eq!(state.modal_value, "A");
        assert_eq!(state.modal_name, "", "the other field is left alone");
    }
}
