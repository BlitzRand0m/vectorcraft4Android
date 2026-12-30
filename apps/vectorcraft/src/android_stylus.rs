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
use vectorcraft_ui_egui::stylus::{PenPose, PenSample, StylusFeed};
use vectorcraft_ui_egui::touch::{self, Source};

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
        }
    }
}

/// The pen feed written by Android motion event handlers.
static FEED: OnceLock<StylusFeed> = OnceLock::new();

/// Returns the singleton [`StylusFeed`] for Android.
pub fn start() -> StylusFeed {
    FEED.get_or_init(StylusFeed::on_ui_thread).clone()
}

/// Custom button configuration added via keyboard modal.
#[derive(Clone, Debug)]
pub struct CustomButton {
    pub label: String,
    pub keys: Vec<egui::Key>,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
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

thread_local! {
    static STYLUS_STATE: RefCell<StylusState> = RefCell::new(StylusState::default());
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

    if let Some(pen) = pen_opt {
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

fn show_keyboard_modal(ctx: &egui::Context) {
    STYLUS_STATE.with(|state| {
        let mut s = state.borrow_mut();
        if !s.show_keyboard_modal {
            return;
        }

        egui::Window::new("PC Keyboard Chord Builder")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.heading("Select Chord Keys & Modifiers");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.modal_selected_shift, "Shift");
                    ui.checkbox(&mut s.modal_selected_ctrl, "Ctrl");
                    ui.checkbox(&mut s.modal_selected_alt, "Alt");
                });
                ui.separator();
                ui.label("Select keys (click to toggle):");

                let keys_to_show = [
                    (egui::Key::A, "A"), (egui::Key::B, "B"), (egui::Key::C, "C"), (egui::Key::D, "D"),
                    (egui::Key::E, "E"), (egui::Key::F, "F"), (egui::Key::G, "G"), (egui::Key::H, "H"),
                    (egui::Key::I, "I"), (egui::Key::J, "J"), (egui::Key::K, "K"), (egui::Key::L, "L"),
                    (egui::Key::M, "M"), (egui::Key::N, "N"), (egui::Key::O, "O"), (egui::Key::P, "P"),
                    (egui::Key::Q, "Q"), (egui::Key::R, "R"), (egui::Key::S, "S"), (egui::Key::T, "T"),
                    (egui::Key::U, "U"), (egui::Key::V, "V"), (egui::Key::W, "W"), (egui::Key::X, "X"),
                    (egui::Key::Y, "Y"), (egui::Key::Z, "Z"),
                    (egui::Key::Num0, "0"), (egui::Key::Num1, "1"), (egui::Key::Num2, "2"), (egui::Key::Num3, "3"),
                    (egui::Key::Num4, "4"), (egui::Key::Num5, "5"), (egui::Key::Num6, "6"), (egui::Key::Num7, "7"),
                    (egui::Key::Num8, "8"), (egui::Key::Num9, "9"),
                    (egui::Key::Space, "Space"), (egui::Key::Enter, "Enter"), (egui::Key::Escape, "Esc"),
                    (egui::Key::Backspace, "Backspace"), (egui::Key::Delete, "Delete"),
                ];

                egui::Grid::new("keyboard_modal_grid").num_columns(6).show(ui, |ui| {
                    for (i, (k, name)) in keys_to_show.iter().enumerate() {
                        let selected = s.modal_selected_keys.contains(k);
                        let bg = if selected { egui::Color32::from_rgb(50, 120, 220) } else { egui::Color32::from_black_alpha(100) };
                        if ui.add(egui::Button::new(egui::RichText::new(*name).monospace().size(12.0)).fill(bg)).clicked() {
                            if selected {
                                s.modal_selected_keys.retain(|x| x != k);
                            } else {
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
                    if ui.button("Готово").clicked() {
                        if !s.modal_selected_keys.is_empty() || s.modal_selected_shift || s.modal_selected_ctrl || s.modal_selected_alt {
                            let mut label_parts = vec![];
                            if s.modal_selected_ctrl { label_parts.push("Ctrl".to_string()); }
                            if s.modal_selected_shift { label_parts.push("Shift".to_string()); }
                            if s.modal_selected_alt { label_parts.push("Alt".to_string()); }
                            for k in &s.modal_selected_keys {
                                label_parts.push(format!("{:?}", k));
                            }
                            let label = label_parts.join("+");
                           let keys = s.modal_selected_keys.clone();
let shift = s.modal_selected_shift;
let ctrl = s.modal_selected_ctrl;
let alt = s.modal_selected_alt;
s.custom_buttons.push(CustomButton {
    label,
    keys,
    shift,
    ctrl,
    alt,
});
                        }
                        s.show_keyboard_modal = false;
                        s.modal_selected_keys.clear();
                        s.modal_selected_shift = false;
                        s.modal_selected_ctrl = false;
                        s.modal_selected_alt = false;
                    }
                    if ui.button("Отмена").clicked() {
                        s.show_keyboard_modal = false;
                        s.modal_selected_keys.clear();
                        s.modal_selected_shift = false;
                        s.modal_selected_ctrl = false;
                        s.modal_selected_alt = false;
                    }
                });
            });
    });
}

/// Renders a sliding drawer on the right side of the screen with a tab `◀` / `▶`
/// and buttons for modifiers (`Shift`, `Alt`, `Ctrl`), editing actions (`Undo`, `Redo`, `Delete`, `Duplicate`, `Group`, `Snap`, `▶`, `+`),
/// supporting auto-reset and custom keyboard chord buttons in two columns.
pub fn show_stylus_drawer(ctx: &egui::Context) {
    show_keyboard_modal(ctx);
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
                if ui.add(egui::Button::new(egui::RichText::new("◀").monospace().size(14.0)).fill(egui::Color32::TRANSPARENT)).clicked() {
                    STYLUS_STATE.with(|s| s.borrow_mut().drawer_open = true);
                }
            });
    } else {
        // Expanded: sliding drawer on the right side
        let (shift, alt, ctrl, custom_buttons) = STYLUS_STATE.with(|state| {
            let s = state.borrow();
            (s.sticky_shift, s.sticky_alt, s.sticky_ctrl, s.custom_buttons.clone())
        });

        egui::Window::new("StylusDrawer")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(0.0, 0.0))
            .frame(egui::Frame::window(&ctx.global_style()).fill(egui::Color32::from_black_alpha(200)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("▶").monospace().size(14.0)).fill(egui::Color32::TRANSPARENT)).clicked() {
                        STYLUS_STATE.with(|s| s.borrow_mut().drawer_open = false);
                    }
                    ui.label(egui::RichText::new("Tools").strong().size(12.0));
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
                all_items.push(("+".to_string(), Box::new(|s| s.show_keyboard_modal = true)));

                for cb in custom_buttons {
                    let keys = cb.keys.clone();
                    let shift_b = cb.shift;
                    let ctrl_b = cb.ctrl;
                    let alt_b = cb.alt;
                    let label = cb.label.clone();
                    all_items.push((label, Box::new(move |s| send_chord_action(s, &keys, shift_b, ctrl_b, alt_b))));
                }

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

                        if ui.add(egui::Button::new(egui::RichText::new(name).monospace().size(12.0)).fill(bg)).clicked() {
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
            });
    }
}

/// Compatibility alias for show_stylus_drawer
pub fn show_floating_modifiers(ctx: &egui::Context) {
    show_stylus_drawer(ctx);
}

/// Rewrites pointer contact buttons when the stylus barrel button is pressed,
/// and injects sticky modifiers and pending actions/events.
pub fn raw_input_hook(raw: &mut egui::RawInput) {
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
