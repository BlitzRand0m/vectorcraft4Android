//! Touch gestures on the canvas (Preferences › Devices › Enable Touch Gestures, #585): a tap with
//! two fingers undoes, one with three redoes.
//!
//! egui hands every finger's contact over as [`egui::Event::Touch`] (winit reads them from the
//! system: `WM_POINTER` on Windows), and makes the first finger the mouse pointer too. So the first
//! finger has pressed on the canvas by the time a second lands: that press is dropped then
//! ([`Taps::feed`] says [`Touch::Fingers`]), and the tap undoes what came before it.
//!
//! Where the platform tells a pen from a finger (the web shell reads Pointer Events: an iPad with
//! an Apple Pencil; the Android shell reads `AMotionEvent`), it says which drives the pointer
//! ([`set_source`]). Once a pen has been seen in this session,
//! fingers only navigate: pinch, two-finger pan and the taps; a finger or a resting palm never
//! presses a tool on the canvas.
//!
//! Palm rejection — a palm resting on the screen is no finger of the hand:
//! - While the pen touches the screen ([`set_pen_contact`], written by the shell that reads the
//!   pen), every touch contact is the writing hand's: it draws and clicks nothing, makes no tap of
//!   the history gestures, and never ends the pen's stroke.
//! - A contact the platform measured as palm-sized ([`report_contact_patch`]: `AXIS_TOUCH_MAJOR`
//!   and `AXIS_TOUCH_MINOR` on Android), or one landing on another contact of its hand, is a palm
//!   too. A palm makes no tap: two fingers tapping beside a resting palm still undo.
//! - A palm a shell reads itself, of which the canvas's contacts know nothing, is reported with
//!   [`report_palm`]: it lets no tool press begin and cancels no stroke the pen makes.
//! - A palm never presses: the canvas begins no tool press while one is down.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use egui::{Pos2, TouchId, TouchPhase};

/// What drives the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// A mouse or trackpad, or a platform that can't tell (the desktop apps).
    #[default]
    Mouse,
    /// A pen (Apple Pencil, a stylus).
    Pen,
    /// A finger on a touch screen.
    Finger,
}

thread_local! {
    static SOURCE: Cell<Source> = const { Cell::new(Source::Mouse) };
    static PEN_SEEN: Cell<bool> = const { Cell::new(false) };
    /// The pen touches the screen (a shell that reads the pen writes it).
    static PEN_CONTACT: Cell<bool> = const { Cell::new(false) };
    /// The contacts the platform measured as palm-sized, by id, and their sizes in points.
    static PATCHES: RefCell<VecDeque<(TouchId, (f32, f32))>> = const { RefCell::new(VecDeque::new()) };
    /// Palms a shell reported down ([`report_palm`]).
    static PALMS: Cell<u32> = const { Cell::new(0) };
}

/// The pointer's presses now come from `source`; a pen makes fingers navigate only from then on.
pub fn set_source(source: Source) {
    SOURCE.with(|s| s.set(source));
    if source == Source::Pen {
        PEN_SEEN.with(|p| p.set(true));
    }
}

/// What drives the pointer now ([`set_source`]).
pub fn source() -> Source {
    SOURCE.with(Cell::get)
}

/// The pointer's presses come from a finger (a touch contact): it draws nothing on the canvas
/// (`is_pen` and `is_mouse` say the other sources).
pub fn is_touch() -> bool {
    SOURCE.with(Cell::get) == Source::Finger
}

/// The pointer's presses come from a pen (a stylus).
pub fn is_pen() -> bool {
    SOURCE.with(Cell::get) == Source::Pen
}

/// The pointer's presses come from a mouse, or a platform that can't tell (the desktop apps).
pub fn is_mouse() -> bool {
    SOURCE.with(Cell::get) == Source::Mouse
}

/// The pointer's presses come from a finger: they navigate and move nothing on the canvas.
pub(crate) fn pointer_is_finger() -> bool {
    is_touch()
}

/// A finger is blocked from the canvas's tools and objects (Preferences › General › Block finger
/// for tools and objects): with it on, a finger's press selects no tool, starts no pan of the view
/// and moves no object, anchor, handle or artboard; a pen, the mouse and the two-finger gestures
/// work as before.
pub(crate) fn finger_blocked(prefs: &vectorcraft_engine::Prefs) -> bool {
    prefs.block_finger && is_touch()
}

/// A finger is blocked (`block`) while it drives the pointer ([`finger_blocked`], for callers
/// that hold the setting and not the preferences).
pub fn finger_blocked_with(block: bool) -> bool {
    block && is_touch()
}

/// A palm a shell reads itself rests on the screen (`false`: it lifted): the canvas's contacts
/// know nothing of it, so it lets no tool press begin ([`palm_reporting`]) and spoils the taps in
/// progress; a stroke the pen makes goes on untouched.
pub fn report_palm(down: bool) {
    PALMS.with(|p| p.set(if down { p.get().saturating_add(1) } else { p.get().saturating_sub(1) }));
}

/// A palm a shell reported rests on the screen ([`report_palm`]).
pub(crate) fn palm_reporting() -> bool {
    PALMS.with(Cell::get) > 0
}

/// The pen touches the screen (`false`: it lifted, or hovers).
///
/// While it does, every finger contact is a palm: the hand writes with the pen, and the contacts
/// it makes on the screen are ignored — they draw and click nothing, they make no tap of the
/// history gestures, and they never end the pen's stroke.
pub fn set_pen_contact(down: bool) {
    PEN_CONTACT.with(|c| c.set(down));
}

/// The pen touches the screen: every finger contact is a palm ([`set_pen_contact`]).
pub fn pen_contact() -> bool {
    PEN_CONTACT.with(Cell::get)
}

/// Report the contact patch of a touch `id` the platform measured: an ellipse `width` by `height`,
/// in screen points (Android's `AXIS_TOUCH_MAJOR` and `AXIS_TOUCH_MINOR`, divided by the display
/// density). A contact whose patch is palm-sized ([`patch_is_palm`]) rejects that contact for as
/// long as it stays down: it draws, clicks and taps nothing.
///
/// A platform that measures no contact patch reports none, and rejects palms only while the pen
/// touches the screen and by the fingers a hand makes around them.
pub fn report_contact_patch(id: TouchId, width: f32, height: f32) {
    if !width.is_finite() || !height.is_finite() {
        return;
    }
    let size = (width.abs(), height.abs());
    if !patch_is_palm(size) {
        // A contact measured a fingertip (a contact id is reused): it is no palm either.
        contact_ended(id);
        return;
    }
    PATCHES.with(|p| {
        let mut p = p.borrow_mut();
        match p.iter_mut().find(|(d, _)| *d == id) {
            Some(slot) => slot.1 = size,
            None => {
                // Bounded: a platform that never ends a contact cannot grow this list.
                if p.len() >= MAX_PATCHES {
                    p.pop_front();
                }
                p.push_back((id, size));
            }
        }
    });
}

/// How many palm-sized patches are kept: contacts down at once, with room to spare.
const MAX_PATCHES: usize = 32;

/// Whether a contact patch `width` by `height` points is palm-sized: its larger side at least
/// [`PALM_PATCH_POINTS`], a fingertip and a half. A fingertip is about 20–40 points; a palm, or
/// the side of a hand, is far larger.
///
/// The size is in screen points, so the same hand measures the same on any display density.
pub fn patch_is_palm((width, height): (f32, f32)) -> bool {
    width.max(height) >= PALM_PATCH_POINTS
}

/// The larger side, in screen points, from which a contact patch is a palm ([`patch_is_palm`]).
pub const PALM_PATCH_POINTS: f32 = 60.0;

/// The contact `id` was measured as palm-sized: it is a palm for as long as it stays down.
fn patch_is_palm_contact(id: TouchId) -> bool {
    PATCHES.with(|p| p.borrow().iter().any(|(d, _)| *d == id))
}

/// The contact `id` ended, whatever it was: its patch size is forgotten (a contact id is reused).
pub fn contact_ended(id: TouchId) {
    PATCHES.with(|p| p.borrow_mut().retain(|(d, _)| *d != id));
}

/// A touch `id` of this frame the canvas takes for a palm: the platform measured it palm-sized, a
/// shell reported a palm resting on the screen, or the pen touches the screen while the hand rests
/// on it.
pub fn is_palm(id: TouchId) -> bool {
    patch_is_palm_contact(id) || pen_contact() || palm_reporting()
}

/// The writing hand rests on the screen: a palm-sized contact patch was measured, a shell reported
/// a palm, or the pen touches the screen (every contact of its hand is the palm). No tool press
/// may begin under it, and no touch gesture may pan or zoom the canvas.
pub(crate) fn palm_contact_down() -> bool {
    pen_contact() || palm_reporting() || PATCHES.with(|p| !p.borrow().is_empty())
}

/// Set the session-only pen policy (reload starts with finger drawing enabled).
pub fn set_pen_seen(seen: bool) {
    PEN_SEEN.with(|p| p.set(seen));
}

/// A pen has been seen.
pub fn pen_seen() -> bool {
    PEN_SEEN.with(Cell::get)
}

/// The press in progress is a finger's while a pen has been seen: it navigates, it doesn't draw.
pub(crate) fn finger_navigates_only() -> bool {
    SOURCE.with(Cell::get) == Source::Finger && pen_seen()
}

/// How long the fingers of a tap may stay down, in seconds.
const TAP_TIME: f64 = 0.5;
/// How far (points) a finger of a tap may move: further, it is a pinch or a pan.
const TAP_SLOP: f32 = 16.0;
/// How long after a tap of the history gestures another may come, in seconds: sooner is a
/// finger's bounce, not a new gesture.
const TAP_COOLDOWN: f64 = 0.35;
/// How far (points) from a palm a contact landing at once with it lands: the side of a hand
/// rests on the screen beside the palm. No two fingers of a deliberate two- or three-finger tap
/// land this close together.
const HAND_SLOP: f32 = 10.0;
/// How nearly at once a contact of the same hand lands as the palm, in seconds.
const HAND_TIME: f64 = 0.05;

/// What a touch event made of the gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    /// A finger landed while another is down: the gesture isn't the first finger's press, nor a
    /// lifted finger's press as it lands again.
    Fingers,
    /// A palm landed: the platform measured it palm-sized, or it landed on another contact of its
    /// hand. No tool press may begin under it.
    Palm,
    /// All fingers lifted from a tap of this many fingers (two or more).
    Tap(usize),
}

/// A finger (or a palm) down: which contact, where it landed and when.
#[derive(Clone, Copy, Debug)]
struct Finger {
    id: TouchId,
    at: Pos2,
    since: f64,
    /// A finger that moved off its spot: no tap.
    moved: bool,
}

/// The fingers down and how the gesture they make has gone so far.
#[derive(Clone, Debug, Default)]
pub(crate) struct Taps {
    /// Each finger down and where it landed.
    down: Vec<Finger>,
    /// The contacts of the writing hand on the screen: a palm, and the contacts landing beside it.
    /// They are no fingers of any gesture.
    palms: Vec<Finger>,
    /// The most fingers down at once in this gesture.
    most: usize,
    /// When its first finger landed.
    start: f64,
    /// The widest gap between two fingers of the gesture as they landed.
    spread: f32,
    /// A finger lifted off its spot or was cancelled: not a tap.
    spoilt: bool,
    /// Two fingers that spread apart or pinched together: not a tap.
    spread_spoilt: Option<(TouchId, TouchId)>,
    /// The fingers of the last tap and when it ran, in seconds: a tap of the same fingers sooner
    /// is their bounce, not another gesture.
    last_tap: Option<(usize, f64)>,
    /// A shell reported a palm resting on the screen ([`report_palm`]): the canvas's contacts know
    /// nothing of it, and no tool press may begin under it either.
    shell_palm: bool,
}

impl Taps {
    /// Follow a finger's `phase` at `pos` (touch `id`) at time `now` (seconds); `palm` when this
    /// contact is the writing hand's ([`is_palm`]).
    ///
    /// A palm is no finger of the gesture: it is kept apart from the fingers down, so a resting
    /// palm neither makes a tap nor spoils one of two fingers tapping beside it. A contact first
    /// taken for a finger and only then measured a palm is rolled back as if it never landed.
    pub(crate) fn feed(&mut self, id: TouchId, phase: TouchPhase, pos: Pos2, now: f64, palm: bool) -> Option<Touch> {
        // A contact the canvas took for a finger, now measured a palm (the platform reported its
        // patch after its start): its finger's part is rolled back, as if it had never landed.
        if palm && !self.palms.iter().any(|f| f.id == id) {
            return self.palm_posed(id, phase, pos, now);
        }
        // A contact already known as a palm's, or one landing all but on a contact of its hand
        // (the side of a hand rests on the screen beside the palm), is the hand's too: no two
        // fingers of a deliberate 2- or 3-finger tap land this close together.
        if self.is_hand(id, phase, pos, now) {
            return self.hand_feed(id, phase, pos, now);
        }
        match phase {
            TouchPhase::Start => {
                if self.down.is_empty() {
                    // A new gesture: the fingers before it are done (a palm resting keeps its
                    // place, and the taps keep their cooldown).
                    self.forget();
                    self.start = now;
                }
                if !self.down.iter().any(|f| f.id == id) {
                    self.down.push(Finger { id, at: pos, since: now, moved: false });
                }
                self.most = self.most.max(self.down.len());
                self.spread = self.widest_pair(id, pos).0;
                (self.down.len() >= 2).then_some(Touch::Fingers)
            }
            TouchPhase::Move => self.finger_moved(id, pos),
            TouchPhase::End | TouchPhase::Cancel => self.lifted(id, phase, now),
        }
    }

    /// A contact first taken for a finger and only now measured a palm: its finger's part is
    /// rolled back, as if it had never landed.
    fn palm_posed(&mut self, id: TouchId, phase: TouchPhase, pos: Pos2, now: f64) -> Option<Touch> {
        let was_finger = self.roll_back_finger(id);
        if matches!(phase, TouchPhase::End | TouchPhase::Cancel) || (phase != TouchPhase::Start && !was_finger) {
            return None;
        }
        self.palms.push(Finger { id, at: pos, since: now, moved: false });
        Some(Touch::Palm)
    }

    /// Whether this contact is one of the writing hand's: a palm down already, or one landing all
    /// but on a contact of its hand.
    fn is_hand(&self, id: TouchId, phase: TouchPhase, pos: Pos2, now: f64) -> bool {
        self.palms.iter().any(|f| f.id == id)
            || (phase == TouchPhase::Start
                && self.palms.iter().any(|f| f.at.distance(pos) <= HAND_SLOP && now - f.since <= HAND_TIME))
    }

    /// A contact of the writing hand's: it is kept in `palms`, never in the fingers down.
    fn hand_feed(&mut self, id: TouchId, phase: TouchPhase, pos: Pos2, now: f64) -> Option<Touch> {
        match phase {
            TouchPhase::Start => {
                self.roll_back_finger(id);
                if !self.palms.iter().any(|f| f.id == id) {
                    self.palms.push(Finger { id, at: pos, since: now, moved: false });
                }
                Some(Touch::Palm)
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.palms.retain(|f| f.id != id);
                None
            }
            TouchPhase::Move => None,
        }
    }

    /// A finger moved: off its spot, or with the others spread apart, it makes the gesture no tap.
    fn finger_moved(&mut self, id: TouchId, pos: Pos2) -> Option<Touch> {
        let Some(i) = self.down.iter().position(|f| f.id == id) else { return None };
        let moved = self.down.get(i).is_some_and(|f| f.at.distance(pos) > TAP_SLOP);
        if let Some(f) = self.down.get_mut(i) {
            f.moved |= moved;
        }
        if self.down.len() >= 2 {
            let (widest, pair) = self.widest_pair(id, pos);
            if (widest - self.spread).abs() > TAP_SLOP && self.spread_spoilt.is_none() {
                self.spread_spoilt = Some(pair);
            }
        }
        None
    }

    /// A finger lifted (or was cancelled): a tap of two or more fingers runs once the last one
    /// lifts.
    fn lifted(&mut self, id: TouchId, phase: TouchPhase, now: f64) -> Option<Touch> {
        let known = self.down.len();
        let lifted = self.down.iter().find(|f| f.id == id).copied();
        self.down.retain(|f| f.id != id);
        if self.down.len() == known {
            return None;
        }
        self.spoilt |= phase == TouchPhase::Cancel || now - self.start > TAP_TIME || lifted.is_some_and(|f| f.moved);
        if !self.down.is_empty() || self.spoilt || self.spread_spoilt.is_some() || self.most < 2 {
            return None;
        }
        // A tap of the same fingers coming on the heels of the last one is a bounce, not another
        // gesture; three fingers after two are the redo after the undo.
        if self.last_tap.is_some_and(|(fingers, last)| fingers == self.most && now - last < TAP_COOLDOWN) {
            return None;
        }
        self.last_tap = Some((self.most, now));
        Some(Touch::Tap(self.most))
    }

    /// Roll back the finger `id` from the gesture, as if it had never landed: returns whether it
    /// was one of its fingers.
    fn roll_back_finger(&mut self, id: TouchId) -> bool {
        let Some(i) = self.down.iter().position(|f| f.id == id) else { return false };
        self.down.remove(i);
        self.most = self.most.saturating_sub(1).max(self.down.len());
        if self.spread_spoilt.is_some_and(|(a, b)| a == id || b == id) {
            self.spread_spoilt = None;
        }
        if self.down.is_empty() {
            self.most = 0;
            self.start = 0.0;
            self.spread = 0.0;
            self.spoilt = false;
            self.spread_spoilt = None;
        } else {
            self.start = self.down.iter().map(|f| f.since).fold(f64::MAX, f64::min);
            self.spread = self.widest_down();
        }
        true
    }

    /// The widest gap between two of the fingers down, with `id` at `pos` and the others where
    /// they landed, and the two fingers it lies between.
    fn widest_pair(&self, id: TouchId, pos: Pos2) -> (f32, (TouchId, TouchId)) {
        let at = |f: &Finger| if f.id == id { pos } else { f.at };
        let mut widest: f32 = 0.0;
        let mut pair = (id, id);
        for (i, a) in self.down.iter().enumerate() {
            for b in self.down.iter().skip(i + 1) {
                let d = at(a).distance(at(b));
                if d > widest {
                    widest = d;
                    pair = (a.id, b.id);
                }
            }
        }
        (widest, pair)
    }

    /// The widest gap between two of the fingers down, where they landed.
    fn widest_down(&self) -> f32 {
        let mut widest: f32 = 0.0;
        for (i, a) in self.down.iter().enumerate() {
            for b in self.down.iter().skip(i + 1) {
                widest = widest.max(a.at.distance(b.at));
            }
        }
        widest
    }

    /// A contact of the gesture is down (a palm of the writing hand's counts).
    pub(crate) fn is_down(&self) -> bool {
        !self.down.is_empty() || !self.palms.is_empty()
    }

    /// The writing hand rests on the canvas: no tool press may begin under it.
    pub(crate) fn palm_down(&self) -> bool {
        !self.palms.is_empty() || self.shell_palm || palm_contact_down()
    }

    /// A palm a shell reported rests on the screen (`down`), or lifted from it.
    pub(crate) fn set_shell_palm(&mut self, down: bool) {
        self.shell_palm = down;
    }

    /// Forget the fingers down and how they came: the contacts after them make a gesture of their
    /// own (the pen wrote over them, or a palm landed).
    pub(crate) fn forget(&mut self) {
        let (last_tap, palms, shell_palm) = (self.last_tap, self.palms.clone(), self.shell_palm);
        *self = Self { last_tap, palms, shell_palm, ..Self::default() };
    }
}

/// The command a tap of `fingers` runs: two undo, three redo.
pub(crate) fn tap_command(fingers: usize) -> Option<&'static str> {
    match fingers {
        2 => Some("edit.undo"),
        3 => Some("edit.redo"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u64) -> TouchId {
        TouchId(n)
    }

    #[test]
    fn two_and_three_finger_taps() {
        let mut t = Taps::default();
        let p = Pos2::new(100.0, 100.0);
        assert_eq!(t.feed(id(1), TouchPhase::Start, p, 0.0, false), None);
        assert_eq!(t.feed(id(2), TouchPhase::Start, p + egui::vec2(60.0, 0.0), 0.05, false), Some(Touch::Fingers));
        assert!(t.is_down());
        assert_eq!(t.feed(id(1), TouchPhase::Move, p + egui::vec2(3.0, 2.0), 0.1, false), None);
        assert_eq!(t.feed(id(1), TouchPhase::End, p, 0.15, false), None, "one finger still down");
        assert_eq!(t.feed(id(2), TouchPhase::End, p, 0.2, false), Some(Touch::Tap(2)));
        assert!(!t.is_down());
        // Three fingers.
        for (n, at) in [(4, 0.0), (5, 0.02), (6, 0.04)] {
            t.feed(id(n), TouchPhase::Start, p, 1.0 + at, false);
        }
        let ends: Vec<_> = [4, 5, 6].into_iter().map(|n| t.feed(id(n), TouchPhase::End, p, 1.2, false)).collect();
        assert_eq!(ends, [None, None, Some(Touch::Tap(3))]);
        assert_eq!((tap_command(2), tap_command(3), tap_command(1)), (Some("edit.undo"), Some("edit.redo"), None));
    }

    #[test]
    fn a_pinch_a_long_press_a_cancel_or_one_finger_is_no_tap() {
        let p = Pos2::new(100.0, 100.0);
        let gesture = |moved: f32, held: f64, last: TouchPhase, fingers: u64| {
            let mut t = Taps::default();
            for n in 0..fingers {
                t.feed(id(n), TouchPhase::Start, p, 0.0, false);
            }
            t.feed(id(0), TouchPhase::Move, p + egui::vec2(moved, 0.0), held / 2.0, false);
            (0..fingers).filter_map(|n| t.feed(id(n), if n + 1 == fingers { last } else { TouchPhase::End }, p, held, false)).last()
        };
        assert_eq!(gesture(0.0, 0.2, TouchPhase::End, 2), Some(Touch::Tap(2)));
        assert_eq!(gesture(40.0, 0.2, TouchPhase::End, 2), None, "a pinch");
        assert_eq!(gesture(0.0, 0.9, TouchPhase::End, 2), None, "held too long");
        assert_eq!(gesture(0.0, 0.2, TouchPhase::Cancel, 2), None, "cancelled");
        assert_eq!(gesture(0.0, 0.2, TouchPhase::End, 1), None, "a pen or one finger");
    }

    /// The fingers of a tap that spread apart and pinch back together are a pinch, not a tap.
    #[test]
    fn fingers_spreading_apart_are_no_tap() {
        let p = Pos2::new(100.0, 100.0);
        let mut t = Taps::default();
        t.feed(id(1), TouchPhase::Start, p, 0.0, false);
        t.feed(id(2), TouchPhase::Start, p + egui::vec2(40.0, 0.0), 0.02, false);
        // Both fingers move away from each other, each within the tap's slop of its own spot.
        t.feed(id(1), TouchPhase::Move, p - egui::vec2(10.0, 0.0), 0.05, false);
        t.feed(id(2), TouchPhase::Move, p + egui::vec2(50.0, 0.0), 0.05, false);
        let ends: Vec<_> = [1, 2].into_iter().map(|n| t.feed(id(n), TouchPhase::End, p, 0.2, false)).collect();
        assert_eq!(ends, [None, None], "the fingers spread apart");
    }

    /// A tap that comes on the heels of the last is a finger's bounce, not another gesture.
    #[test]
    fn a_tap_too_soon_after_another_does_nothing() {
        let p = Pos2::new(100.0, 100.0);
        let mut t = Taps::default();
        let tap = |t: &mut Taps, at: f64| {
            t.feed(id(1), TouchPhase::Start, p, at, false);
            t.feed(id(2), TouchPhase::Start, p + egui::vec2(60.0, 0.0), at + 0.02, false);
            t.feed(id(1), TouchPhase::End, p, at + 0.05, false);
            t.feed(id(2), TouchPhase::End, p, at + 0.05, false)
        };
        assert_eq!(tap(&mut t, 0.0), Some(Touch::Tap(2)));
        assert_eq!(tap(&mut t, 0.1), None, "too soon: a bounce");
        assert_eq!(tap(&mut t, 1.0), Some(Touch::Tap(2)), "later: a new tap");
    }

    /// Three fingers right after two redo at once; a quick repeat of the same tap is still a bounce.
    #[test]
    fn a_three_finger_tap_follows_a_two_finger_tap() {
        let p = Pos2::new(100.0, 100.0);
        let mut t = Taps::default();
        let tap = |t: &mut Taps, fingers: u64, at: f64| {
            for n in 0..fingers {
                t.feed(id(n), TouchPhase::Start, p + egui::vec2(n as f32 * 60.0, 0.0), at, false);
            }
            (0..fingers).filter_map(|n| t.feed(id(n), TouchPhase::End, p, at + 0.1, false)).last()
        };
        assert_eq!(tap(&mut t, 2, 0.0), Some(Touch::Tap(2)));
        assert_eq!(tap(&mut t, 2, 0.2), None, "two fingers again too soon: a bounce");
        assert_eq!(tap(&mut t, 3, 0.3), Some(Touch::Tap(3)), "three after two: redo");
        assert_eq!(tap(&mut t, 3, 0.5), None, "three fingers again too soon: a bounce");
    }

    /// A palm measured only after its start is rolled back: it counts for no finger, and one finger
    /// tapping beside it makes no tap.
    #[test]
    fn a_palm_seen_as_a_finger_first_is_rolled_back() {
        let p = Pos2::new(100.0, 100.0);
        let mut t = Taps::default();
        assert_eq!(t.feed(id(1), TouchPhase::Start, p, 0.0, false), None);
        assert_eq!(t.feed(id(1), TouchPhase::Move, p + egui::vec2(2.0, 0.0), 0.01, true), Some(Touch::Palm), "rolled back as a palm");
        assert_eq!(t.feed(id(2), TouchPhase::Start, p + egui::vec2(80.0, 0.0), 0.02, false), None, "one finger beside a palm");
        assert_eq!(t.feed(id(2), TouchPhase::End, p, 0.2, false), None, "one finger makes no tap");
        assert_eq!(t.feed(id(1), TouchPhase::End, p, 0.25, false), None, "a palm makes no tap");
        // Two fingers tapping beside the palm still undo.
        assert_eq!(t.feed(id(3), TouchPhase::Start, p + egui::vec2(80.0, 0.0), 1.0, false), None);
        assert_eq!(t.feed(id(4), TouchPhase::Start, p + egui::vec2(140.0, 0.0), 1.01, false), Some(Touch::Fingers));
        t.feed(id(3), TouchPhase::End, p, 1.1, false);
        assert_eq!(t.feed(id(4), TouchPhase::End, p, 1.11, false), Some(Touch::Tap(2)));
    }

    /// Palm rejection: a contact the platform measured palm-sized, or one landing on another of its
    /// hand, is the writing hand's. It presses nothing and makes no tap, while two fingers tapping
    /// beside a resting palm still undo.
    #[test]
    fn palms_press_nothing_and_make_no_tap() {
        let p = Pos2::new(100.0, 100.0);
        // A palm-sized patch: measured by the platform, in screen points.
        assert!(patch_is_palm((140.0, 120.0)) && patch_is_palm((70.0, 30.0)), "a palm or the side of a hand");
        assert!(!patch_is_palm((40.0, 36.0)) && !patch_is_palm((55.0, 50.0)), "a fingertip");
        report_contact_patch(id(9), 140.0, 120.0);
        assert!(is_palm(id(9)) && !is_palm(id(8)));
        let mut t = Taps::default();
        assert_eq!(t.feed(id(9), TouchPhase::Start, p, 0.0, true), Some(Touch::Palm));
        assert!(t.palm_down());
        // A second contact of that hand, landing at once right beside the palm, is its too.
        assert_eq!(t.feed(id(10), TouchPhase::Start, p + egui::vec2(4.0, 2.0), 0.01, false), Some(Touch::Palm));
        assert!(t.palm_down());
        // Two fingers landing further away, and lifting, tap undo beside the resting palm.
        assert_eq!(t.feed(id(11), TouchPhase::Start, p + egui::vec2(90.0, 0.0), 0.02, false), None);
        assert_eq!(t.feed(id(12), TouchPhase::Start, p + egui::vec2(150.0, 0.0), 0.03, false), Some(Touch::Fingers));
        t.feed(id(11), TouchPhase::End, p, 0.15, false);
        assert_eq!(t.feed(id(12), TouchPhase::End, p, 0.16, false), Some(Touch::Tap(2)), "palms are no fingers of the tap");
        assert_eq!(t.feed(id(9), TouchPhase::End, p, 0.2, false), None, "a palm makes no tap");
        assert_eq!(t.feed(id(10), TouchPhase::End, p, 0.2, false), None, "nor its hand's other contacts");
        assert!(!t.is_down() && !t.palm_down(), "the hand lifted");
        // A palm of its own, with no tap beside it, makes no tap either.
        contact_ended(id(9));
        let mut t = Taps::default();
        assert_eq!(t.feed(id(7), TouchPhase::Start, p, 0.0, true), Some(Touch::Palm));
        assert_eq!(t.feed(id(7), TouchPhase::End, p, 0.1, false), None);
        assert!(!t.palm_down());
    }

    #[test]
    fn fingers_navigate_only_once_a_pen_was_seen() {
        set_pen_seen(false);
        set_source(Source::Finger);
        assert!(!finger_navigates_only(), "no pen yet: a finger draws");
        set_source(Source::Pen);
        assert!(pen_seen() && !finger_navigates_only());
        set_source(Source::Finger);
        assert!(finger_navigates_only());
        set_source(Source::Mouse);
        assert!(!finger_navigates_only(), "a mouse still draws");
        set_pen_seen(false);
    }

    /// The source tells a finger from a pen and a mouse: Block finger blocks a finger only, and a
    /// contact measured palm-sized keeps the canvas quiet before any touch gesture runs.
    #[test]
    fn source_tells_finger_pen_and_mouse_and_a_patch_is_a_palm() {
        set_pen_contact(false);
        set_source(Source::Finger);
        assert!(is_touch() && !is_pen() && !is_mouse());
        assert!(finger_blocked_with(true) && !finger_blocked_with(false));
        set_source(Source::Pen);
        assert!(is_pen() && !is_touch() && !finger_blocked_with(true), "the pen is never blocked");
        set_source(Source::Mouse);
        assert!(is_mouse() && !finger_blocked_with(true), "the mouse is never blocked");
        report_contact_patch(id(20), 130.0, 90.0);
        assert!(is_palm(id(20)) && palm_contact_down(), "a large patch is a palm at once");
        report_contact_patch(id(20), 18.0, 16.0);
        assert!(!is_palm(id(20)) && !palm_contact_down(), "a fingertip is no palm");
    }
}
