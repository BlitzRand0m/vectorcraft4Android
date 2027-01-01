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
/// The most keys one bind sends.
const MAX_BIND_KEYS: usize = 8;
/// The file the drawer keeps its open state and binds in, next to `ui.json` in the settings folder.
const STORE_FILE: &str = "stylus_drawer.json";

/// The keys the chord builder offers, with the names a bind saves and shows them under.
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

/// Custom button configuration added via keyboard modal: a chord sent to the app and the name its
/// button in the drawer shows.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomButton {
    pub label: String,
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
            "keys": self.keys.iter().filter_map(|k| key_name(*k)).collect::<Vec<_>>(),
            "shift": self.shift,
            "ctrl": self.ctrl,
            "alt": self.alt,
        })
    }

    /// The bind a settings file row holds; `None` when it names no key and no modifier it knows.
    /// A row without a name is shown under its chord's label.
    fn from_json(v: &Value) -> Option<Self> {
        let keys: Vec<egui::Key> = v
            .get("keys")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(Value::as_str).filter_map(key_from_name).take(MAX_BIND_KEYS).collect())
            .unwrap_or_default();
        let flag = |name: &str| v.get(name).and_then(Value::as_bool).unwrap_or(false);
        let (shift, ctrl, alt) = (flag("shift"), flag("ctrl"), flag("alt"));
        if keys.is_empty() && !shift && !ctrl && !alt {
            return None;
        }
        let given = v.get("label").and_then(Value::as_str).unwrap_or("").trim().chars().take(MAX_BIND_LABEL).collect::<String>();
        let label = if given.is_empty() { chord_label(&keys, shift, ctrl, alt) } else { given };
        Some(Self { label, keys, shift, ctrl, alt })
    }
}

/// State tracking for active stylus contacts, barrel buttons, sticky modifiers, drawer, and custom keyboard modal.
#[derive(Default)]
struct StylusState {
    /// Pointer ID currently recognized as active stylus.
    active_stylus_id: Option<i32>,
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
    /// Whether the right-side sliding drawer is open.
    drawer_open: bool,
    /// Whether the custom keyboard chord modal is open.
    show_keyboard_modal: bool,
    /// Custom buttons added to the bottom of the drawer.
    custom_buttons: Vec<CustomButton>,
    /// The custom bind picked in the drawer (`None`: none picked).
    selected_bind: Option<usize>,
    /// The custom bind the chord builder edits (`None`: it makes a new one).
    editing_bind: Option<usize>,
    /// The name typed for the bind in the chord builder (empty: the chord's label).
    modal_name: String,
    /// Whether the saved drawer state was read from the settings folder (read once).
    loaded: bool,
    /// Pending input events to inject into raw input.
    pending_events: Vec<Event>,
    /// Selected keys in the keyboard chord modal.
    modal_selected_keys: Vec<egui::Key>,
    /// Selected shift in modal.
    modal_selected_shift: bool,
    /// Selected ctrl in modal.
    modal_selected_ctrl: bool,
    /// Selected alt in modal.
    modal_selected_alt: bool,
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

    /// Delete custom bind `index`; returns whether there was one. The picked bind is cleared, and a
    /// chord builder editing a bind closes, as its bind may be the one gone.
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

    /// Open the chord builder for a new bind: no key, no modifier, no name.
    fn open_new_bind_modal(&mut self) {
        self.close_modal();
        self.show_keyboard_modal = true;
    }

    /// Open the chord builder on custom bind `index`, its keys, modifiers and name picked.
    fn open_edit_bind_modal(&mut self, index: usize) {
        let Some(bind) = self.custom_buttons.get(index).cloned() else { return };
        self.close_modal();
        self.editing_bind = Some(index);
        self.selected_bind = Some(index);
        self.modal_selected_keys = bind.keys;
        self.modal_selected_shift = bind.shift;
        self.modal_selected_ctrl = bind.ctrl;
        self.modal_selected_alt = bind.alt;
        self.modal_name = bind.label;
        self.show_keyboard_modal = true;
    }

    /// Close the chord builder and forget what was picked in it.
    fn close_modal(&mut self) {
        self.show_keyboard_modal = false;
        self.editing_bind = None;
        self.modal_name.clear();
        self.modal_selected_keys.clear();
        self.modal_selected_shift = false;
        self.modal_selected_ctrl = false;
        self.modal_selected_alt = false;
    }

    /// Apply the chord builder: put the chord into the bind it edits, or add a new bind at the end
    /// of the drawer's list; a chord with no key and no modifier makes nothing. The chord builder
    /// closes either way. Returns whether the binds changed.
    fn confirm_modal(&mut self) -> bool {
        let has_chord =
            !self.modal_selected_keys.is_empty() || self.modal_selected_shift || self.modal_selected_ctrl || self.modal_selected_alt;
        let mut changed = false;
        if has_chord {
            let name = self.modal_name.trim().chars().take(MAX_BIND_LABEL).collect::<String>();
            let label = if name.is_empty() {
                chord_label(&self.modal_selected_keys, self.modal_selected_shift, self.modal_selected_ctrl, self.modal_selected_alt)
            } else {
                name
            };
            let button = CustomButton {
                label,
                keys: self.modal_selected_keys.clone(),
                shift: self.modal_selected_shift,
                ctrl: self.modal_selected_ctrl,
                alt: self.modal_selected_alt,
            };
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
                if matches!(phase, egui::TouchPhase::Start | egui::TouchPhase::Move) {
                    touch::set_source(Source::Finger);
                } else if ACTIVE_TOUCHES.with(|t| t.borrow().is_empty()) {
                    touch::set_source(Source::Mouse);
                }
            }
            Event::PointerButton { .. } | Event::PointerMoved(_) => {
                if ACTIVE_TOUCHES.with(|t| t.borrow().is_empty()) && touch::source() != Source::Pen {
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

/// The drawer's state as its settings file keeps it: whether the drawer is open and its binds.
fn state_to_json(state: &StylusState) -> Value {
    json!({
        "version": 1,
        "drawer_open": state.drawer_open,
        "binds": state.custom_buttons.iter().map(CustomButton::to_json).collect::<Vec<_>>(),
    })
}

/// The drawer's state a settings file's JSON holds: whether the drawer is open (`false` when the
/// row is missing) and its binds (at most [`MAX_BINDS`], rows that name no chord skipped).
fn state_from_json(v: &Value) -> (bool, Vec<CustomButton>) {
    let open = v.get("drawer_open").and_then(Value::as_bool).unwrap_or(false);
    let binds: Vec<CustomButton> = v
        .get("binds")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(CustomButton::from_json).take(MAX_BINDS).collect())
        .unwrap_or_default();
    (open, binds)
}

/// Read the drawer's saved state into `state`, once: the drawer and binds the last session left come
/// back instead of the defaults, and the defaults are never written over them.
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
    let (open, binds) = state_from_json(&v);
    state.drawer_open = open;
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

/// Open or close the drawer and keep the choice for the next start.
fn set_drawer_open(open: bool) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        load_state(&mut s);
        if s.drawer_open != open {
            s.drawer_open = open;
            save_state(&s);
        }
    });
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
    let is_stylus = matches!(sample.tool_type, TOOL_TYPE_STYLUS | TOOL_TYPE_ERASER);
    let is_finger = sample.tool_type == TOOL_TYPE_FINGER;

    if is_finger {
        // Finger touch event: if a pen was previously seen, palm rejection keeps it as Finger
        // for navigation only; otherwise standard touch.
        return (None, Some(Source::Finger), false);
    }

    if !is_stylus {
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

    if let Some(source) = source_opt {
        touch::set_source(source);
    }

    // Palm rejection: the contact patch of a finger contact (AXIS_TOUCH_MAJOR/MINOR, already in
    // screen points) tells a palm or the side of a hand from a fingertip. A palm-sized contact is
    // rejected for as long as it stays down: it draws, clicks and taps nothing.
    if sample.tool_type == TOOL_TYPE_FINGER && sample.touch_major > 0.0 {
        let id = egui::TouchId::from(sample.pointer_id.max(0) as u64);
        touch::report_contact_patch(id, sample.touch_major, sample.touch_minor);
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
                s.barrel_held = barrel;
                if barrel {
                    s.pending_barrel.push(sample.pointer_id);
                }
            } else if matches!(sample.action, ACTION_UP | ACTION_CANCEL) {
                if s.active_stylus_id == Some(sample.pointer_id) {
                    s.active_stylus_id = None;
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
    } else if sample.tool_type == TOOL_TYPE_MOUSE {
        // Plain mouse moved: clear pen feed
        start().set(None);
    }
}

fn send_key_action(s: &mut StylusState, key: egui::Key, shift: bool, ctrl: bool, alt: bool) {
    let modifiers = egui::Modifiers {
        shift,
        alt,
        ctrl,
        command: ctrl,
        mac_cmd: false,
    };
    s.pending_events.push(Event::ModifiersChanged(modifiers));
    s.pending_events.push(Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    });
    s.pending_events.push(Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers,
    });
}

fn send_chord_action(s: &mut StylusState, keys: &[egui::Key], shift: bool, ctrl: bool, alt: bool) {
    let modifiers = egui::Modifiers {
        shift,
        alt,
        ctrl,
        command: ctrl,
        mac_cmd: false,
    };
    s.pending_events.push(Event::ModifiersChanged(modifiers));
    for &key in keys {
        s.pending_events.push(Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
    }
    for &key in keys.iter().rev() {
        s.pending_events.push(Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        });
    }
}

fn show_keyboard_modal(ctx: &egui::Context, blocked: bool) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        if !s.show_keyboard_modal {
            return;
        }
        let title = if s.editing_bind.is_some() { t("Edit Bind") } else { t("New Bind") };
        let (mut done, mut cancel) = (false, false);

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.heading(t("Select Chord Keys & Modifiers"));
                ui.horizontal(|ui| {
                    ui.add_enabled(!blocked, egui::Checkbox::new(&mut s.modal_selected_shift, "Shift"));
                    ui.add_enabled(!blocked, egui::Checkbox::new(&mut s.modal_selected_ctrl, "Ctrl"));
                    ui.add_enabled(!blocked, egui::Checkbox::new(&mut s.modal_selected_alt, "Alt"));
                });
                ui.horizontal(|ui| {
                    ui.label(t("Name:"));
                    ui.add_enabled(!blocked, egui::TextEdit::singleline(&mut s.modal_name).desired_width(180.0));
                });
                ui.separator();
                ui.label(t("Select keys (click to toggle):"));

                egui::Grid::new("keyboard_modal_grid").num_columns(6).show(ui, |ui| {
                    for (i, (k, name)) in CHORD_KEYS.iter().enumerate() {
                        let selected = s.modal_selected_keys.contains(k);
                        let bg = if selected { egui::Color32::from_rgb(50, 120, 220) } else { egui::Color32::from_black_alpha(100) };
                        if ui.add_enabled(!blocked, egui::Button::new(egui::RichText::new(*name).monospace().size(12.0)).fill(bg)).clicked() {
                            if selected {
                                s.modal_selected_keys.retain(|x| x != k);
                            } else if s.modal_selected_keys.len() < MAX_BIND_KEYS {
                                s.modal_selected_keys.push(*k);
                            }
                        }
                        if (i + 1) % 6 == 0 {
                            ui.end_row();
                        }
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add_enabled(!blocked, egui::Button::new(t("Done"))).clicked() {
                        done = true;
                    }
                    if ui.add_enabled(!blocked, egui::Button::new(t("Cancel"))).clicked() {
                        cancel = true;
                    }
                });
            });

        if done && s.confirm_modal() {
            save_state(&s);
        } else if cancel {
            s.close_modal();
        }
    });
}

/// Pick custom bind `index` in the drawer and send its chord.
fn run_bind(index: usize) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        s.select_bind(index);
        if let Some(bind) = s.custom_buttons.get(index).cloned() {
            send_chord_action(&mut s, &bind.keys, bind.shift, bind.ctrl, bind.alt);
        }
    });
}

/// Open the chord builder on custom bind `index`, its keys, modifiers and name picked.
fn edit_bind(index: usize) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        load_state(&mut s);
        s.open_edit_bind_modal(index);
    });
}

/// Delete custom bind `index` and save the drawer's state at once.
fn delete_bind(index: usize) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        load_state(&mut s);
        if s.delete_bind(index) {
            save_state(&s);
        }
    });
}

/// The custom binds in the drawer: each button picks the bind and sends its chord, its Edit button
/// opens the chord builder on it and its Delete button removes it; the picked bind is highlighted.
fn show_custom_binds(ui: &mut egui::Ui, binds: &[CustomButton], selected: Option<usize>, blocked: bool) {
    ui.separator();
    ui.label(egui::RichText::new(t("Custom Binds")).strong().size(12.0));
    for (i, cb) in binds.iter().enumerate() {
        ui.horizontal(|ui| {
            let bg = if selected == Some(i) {
                egui::Color32::from_rgb(50, 120, 220)
            } else {
                egui::Color32::from_black_alpha(120)
            };
            if ui.add_enabled(!blocked, egui::Button::new(egui::RichText::new(&cb.label).monospace().size(12.0)).fill(bg)).clicked() {
                run_bind(i);
            }
            if ui.add_enabled(!blocked, egui::Button::new(t("Edit Bind"))).clicked() {
                edit_bind(i);
            }
            if ui.add_enabled(!blocked, egui::Button::new(t("Delete Bind"))).clicked() {
                delete_bind(i);
            }
        });
    }
}

/// Renders a sliding drawer on the right side of the screen with a tab `◀` / `▶`
/// and buttons for modifiers (`Shift`, `Alt`, `Ctrl`), editing actions (`Undo`, `Redo`, `Delete`, `Duplicate`, `Group`, `Snap`, `▶`, `+`),
/// supporting auto-reset and custom keyboard chord buttons. Its open state and the custom binds are
/// kept in the settings folder and come back at the next start.
pub fn show_stylus_drawer(ctx: &egui::Context, block_finger: bool) {
    // The saved state is read before anything is drawn or changed, so the defaults never overwrite it.
    STYLUS_STATE.with(|state| load_state(&mut state.borrow_mut()));
    let blocked = touch::finger_blocked_with(block_finger);
    show_keyboard_modal(ctx, blocked);
    super::host_services::render_android_browser(ctx);
    let drawer_open = STYLUS_STATE.with(|state| state.borrow().drawer_open);

    if !drawer_open {
        // Collapsed: subtle tab `◀` on the right edge, centered vertically, not reaching top/bottom
        egui::Window::new("StylusTab")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(0.0, 0.0))
            .frame(egui::Frame::window(&ctx.global_style()).fill(egui::Color32::from_black_alpha(150)))
            .show(ctx, |ui| {
                if ui.add_enabled(!blocked, egui::Button::new(egui::RichText::new("◀").monospace().size(14.0)).fill(egui::Color32::TRANSPARENT)).clicked() {
                    set_drawer_open(true);
                }
            });
    } else {
        // Expanded: sliding drawer on the right side
        let (shift, alt, ctrl, custom_buttons, selected_bind) = STYLUS_STATE.with(|state| {
            let s = state.borrow();
            (s.sticky_shift, s.sticky_alt, s.sticky_ctrl, s.custom_buttons.clone(), s.selected_bind)
        });

        egui::Window::new("StylusDrawer")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(0.0, 0.0))
            .frame(egui::Frame::window(&ctx.global_style()).fill(egui::Color32::from_black_alpha(200)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.add_enabled(!blocked, egui::Button::new(egui::RichText::new("▶").monospace().size(14.0)).fill(egui::Color32::TRANSPARENT)).clicked() {
                        set_drawer_open(false);
                    }
                    ui.label(egui::RichText::new(t("Tools")).strong().size(12.0));
                });
                ui.separator();

                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);

                let mut all_items: Vec<(String, Box<dyn Fn(&mut StylusState)>)> = vec![];

                all_items.push(("Shift".to_string(), Box::new(|s| s.sticky_shift = !s.sticky_shift)));
                all_items.push(("Alt".to_string(), Box::new(|s| s.sticky_alt = !s.sticky_alt)));
                all_items.push(("Ctrl".to_string(), Box::new(|s| s.sticky_ctrl = !s.sticky_ctrl)));

                all_items.push(("Undo".to_string(), Box::new(|s| send_key_action(s, egui::Key::Z, false, true, false))));
                all_items.push(("Redo".to_string(), Box::new(|s| send_key_action(s, egui::Key::Y, false, true, false))));
                all_items.push(("Delete".to_string(), Box::new(|s| send_key_action(s, egui::Key::Delete, false, false, false))));
                all_items.push(("Duplicate".to_string(), Box::new(|s| send_key_action(s, egui::Key::D, false, true, false))));
                all_items.push(("Group".to_string(), Box::new(|s| send_key_action(s, egui::Key::G, false, true, false))));
                all_items.push(("Snap".to_string(), Box::new(|s| send_key_action(s, egui::Key::S, false, false, false))));
                all_items.push(("▶".to_string(), Box::new(|s| send_key_action(s, egui::Key::Enter, false, false, false))));
                all_items.push(("+".to_string(), Box::new(|s| s.open_new_bind_modal())));

                egui::Grid::new("stylus_drawer_grid").num_columns(2).show(ui, |ui| {
                    for (i, (name, action)) in all_items.into_iter().enumerate() {
                        let active = match name.as_str() {
                            "Shift" => shift,
                            "Alt" => alt,
                            "Ctrl" => ctrl,
                            _ => false,
                        };
                        let bg = if active {
                            egui::Color32::from_rgb(50, 120, 220)
                        } else {
                            egui::Color32::from_black_alpha(120)
                        };

                        if ui.add_enabled(!blocked, egui::Button::new(egui::RichText::new(name).monospace().size(12.0)).fill(bg)).clicked() {
                            STYLUS_STATE.with(|s| {
                                let mut st = s.borrow_mut();
                                action(&mut st);
                            });
                        }

                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });

                if !custom_buttons.is_empty() {
                    show_custom_binds(ui, &custom_buttons, selected_bind, blocked);
                }
            });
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
            let s = state.borrow_mut();
            s.pending_barrel.push(1);
            s.barrel_held = true;
        });

        let mut raw = egui::RawInput {
            events: vec![Event::PointerButton {
                pos: Pos2::new(100.0, 100.0),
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
            let s = state.borrow_mut();
            s.pending_barrel.clear();
            s.barrel_held = false;
        });
    }
}
