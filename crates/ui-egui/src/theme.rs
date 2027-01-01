//! Design tokens (four UI brightness levels), fonts and egui style.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Brightness {
    Dark,
    #[default]
    MediumDark,
    MediumLight,
    Light,
}

impl Brightness {
    pub const ALL: [Brightness; 4] = [Brightness::Dark, Brightness::MediumDark, Brightness::MediumLight, Brightness::Light];
    pub fn label(self) -> &'static str {
        match self {
            Brightness::Dark => "Dark",
            Brightness::MediumDark => "Medium Dark",
            Brightness::MediumLight => "Medium Light",
            Brightness::Light => "Light",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Brightness::Dark => "dark",
            Brightness::MediumDark => "mediumDark",
            Brightness::MediumLight => "mediumLight",
            Brightness::Light => "light",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.id().eq_ignore_ascii_case(s) || b.label().eq_ignore_ascii_case(s))
    }
}

/// The interface palettes: the only colours the interface is drawn with.
///
/// A — Native Illustrator Dark: panels, toolbar, menus, fields.
/// B — Adobe Spectrum Dark: Home screen and New Document window.
pub mod palette {
    use egui::Color32;

    /// Palette A — Native Illustrator Dark (panels, toolbar, menus, fields).
    pub mod native {
        /// #323232: outer app frame / deep background.
        pub const FRAME: u32 = 0x323232;
        /// #535353: dock panel background (Properties, Layers, Stroke, Appearance), left toolbar, control bar.
        pub const PANEL: u32 = 0x535353;
        /// #4A4A4A: active document tab and active panel header.
        pub const TAB_ACTIVE: u32 = 0x4A4A4A;
        /// #3E3E3E: inactive and collapsed tabs.
        pub const TAB_INACTIVE: u32 = 0x3E3E3E;
        /// #383838: scrolled wells (layer list, swatch grid, font list).
        pub const WELL: u32 = 0x383838;
        /// #282828: pasteboard around artboards.
        pub const PASTEBOARD: u32 = 0x282828;
        /// #2C2C2C: top dropdown menus and context menus.
        pub const MENU: u32 = 0x2C2C2C;
        /// #4D4D4D: 1px dividers between settings groups.
        pub const DIVIDER: u32 = 0x4D4D4D;
        /// #666666: 1px light top edge of buttons and panels.
        pub const TOP_EDGE: u32 = 0x666666;
        /// #474747: input field background.
        pub const INPUT: u32 = 0x474747;
        /// #5F5F5F: hover of buttons, checkboxes and icons.
        pub const HOVER: u32 = 0x5F5F5F;
        /// #303030: active/pressed button or selected tool.
        pub const ACTIVE: u32 = 0x303030;
        /// #5A5A5A: disabled button.
        pub const DISABLED_BUTTON: u32 = 0x5A5A5A;
        /// #757575: outline of buttons and fields; disabled text and icons.
        pub const STROKE: u32 = 0x757575;
        /// #424242: scrollbar track.
        pub const SCROLL_TRACK: u32 = 0x424242;
        /// #6E6E6E: scrollbar thumb.
        pub const SCROLL_THUMB: u32 = 0x6E6E6E;
        /// #858585: scrollbar thumb under the pointer.
        pub const SCROLL_THUMB_HOVER: u32 = 0x858585;
        /// #F4F4F4: primary text and active icons.
        pub const TEXT: u32 = 0xF4F4F4;
        /// #C7C7C7: field captions, inactive tabs, menu items.
        pub const TEXT_DIM: u32 = 0xC7C7C7;
        /// #C2C2C2: icons at rest.
        pub const ICON: u32 = 0xC2C2C2;
        /// #46A0F5: selection in the UI (active list row, chosen menu item).
        pub const SELECT: u32 = 0x46A0F5;
        /// #5B9BD3: primary default action button.
        pub const PRIMARY: u32 = 0x5B9BD3;
    }

    /// Palette B — Adobe Spectrum Dark (Home screen, New Document window).
    pub mod spectrum {
        /// #252525: page and window background.
        pub const BACKGROUND: u32 = 0x252525;
        /// #2C2C2C: first-level cards and containers.
        pub const SURFACE_1: u32 = 0x2C2C2C;
        /// #323232: second-level surfaces and floating panels.
        pub const SURFACE_2: u32 = 0x323232;
        /// #3E3E3E: background of inactive buttons and dividers.
        pub const INACTIVE: u32 = 0x3E3E3E;
        /// #4A4A4A: standard borders and frames.
        pub const BORDER: u32 = 0x4A4A4A;
        /// #5C5C5C: accent borders under the pointer and disabled background.
        pub const BORDER_HOVER: u32 = 0x5C5C5C;
        /// #6E6E6E: inactive icons and secondary dividers.
        pub const ICON_DISABLED: u32 = 0x6E6E6E;
        /// #909090: placeholders.
        pub const PLACEHOLDER: u32 = 0x909090;
        /// #B3B3B3: secondary text and captions.
        pub const TEXT_SECONDARY: u32 = 0xB3B3B3;
        /// #D5D5D5: primary readable text.
        pub const TEXT: u32 = 0xD5D5D5;
        /// #EFEFEF: headings and active icons.
        pub const TEXT_HEADING: u32 = 0xEFEFEF;
        /// #2A9AF4: main blue accent (checkboxes, active items, blue buttons).
        pub const ACCENT: u32 = 0x2A9AF4;
        /// #0D80D8: accent under the pointer.
        pub const ACCENT_HOVER: u32 = 0x0D80D8;
        /// #0265BB: accent pressed.
        pub const ACCENT_ACTIVE: u32 = 0x0265BB;
        /// #378EF0: focus ring.
        pub const FOCUS: u32 = 0x378EF0;
        /// #33AB84: success status.
        pub const SUCCESS: u32 = 0x33AB84;
    }

    /// A palette colour (`0xRRGGBB`) as an egui colour.
    pub fn color(hex: u32) -> Color32 {
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }
}

/// User Interface › Accent Color: the one colour for what is on, chosen or focused. Every accent is
/// drawn in the interface palette's blues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    Coral,
    #[default]
    Blue,
    Violet,
    Green,
    Amber,
    Pink,
}

impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Coral, Accent::Blue, Accent::Violet, Accent::Green, Accent::Amber, Accent::Pink];
    pub fn id(self) -> &'static str {
        match self {
            Accent::Coral => "coral",
            Accent::Blue => "blue",
            Accent::Violet => "violet",
            Accent::Green => "green",
            Accent::Amber => "amber",
            Accent::Pink => "pink",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id().eq_ignore_ascii_case(s))
    }
    /// (accent, accent_strong) on dark panels and on light ones; the strong one fills buttons.
    fn colors(self, _dark: bool) -> (u32, u32) {
        (palette::native::SELECT, palette::native::PRIMARY)
    }
    /// The accent's colour under the pointer.
    fn hover(self, _dark: bool) -> u32 {
        palette::native::SELECT
    }
}

/// User Interface › Color Scheme: Modern (the default: slate greys and the chosen accent) or
/// Classic (the neutral greys and blue accent of earlier versions). Both keep the same layout,
/// cards and corners; only the colours differ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    #[default]
    Modern,
    Classic,
}

impl Scheme {
    pub const ALL: [Scheme; 2] = [Scheme::Modern, Scheme::Classic];
    pub fn id(self) -> &'static str {
        match self {
            Scheme::Modern => "modern",
            Scheme::Classic => "classic",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id().eq_ignore_ascii_case(s))
    }
}

/// All colours and metrics the UI uses. Never hard-code a colour in a widget.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub dark: bool,
    pub app_bar: Color32,
    pub panel: Color32,
    pub panel_darker: Color32,
    /// Fill of floating windows (menus, tool tips): palette A's menu colour (#2C2C2C).
    pub window: Color32,
    /// Dialog window background and first-level container surfaces (palette B's #2C2C2C on the
    /// Home screen and New Document window).
    pub surface: Color32,
    /// A panel inside a dialog window (the New Document presets' detail column).
    pub window_panel: Color32,
    /// A card or row drawn on `window` (a preset card).
    pub card: Color32,
    /// A card under the pointer or chosen.
    pub card_hover: Color32,
    pub input: Color32,
    pub input_border: Color32,
    pub border: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_disabled: Color32,
    pub icon: Color32,
    pub hover: Color32,
    pub tool_active: Color32,
    pub accent: Color32,
    pub accent_strong: Color32,
    /// The accent under the pointer (palette B darkens #2A9AF4 → #0D80D8).
    pub accent_hover: Color32,
    pub row_selected: Color32,
    pub pasteboard: Color32,
    pub ruler: Color32,
    pub ruler_tick: Color32,
    pub smart_guide: Color32,
    pub guide: Color32,
    pub measure_bg: Color32,
    pub button: Color32,
    pub radius: u8,
    /// Checked checkbox: the box's fill and the tick drawn in it. Idle themes fill the box with the
    /// accent and tick it white; the default theme draws a light grey box with a dark tick.
    pub check_box: Color32,
    pub check_tick: Color32,
    /// Outline of the quiet secondary button (dialog Cancel); transparent where it has none.
    pub secondary_border: Color32,
    /// Field values, button labels, link labels.
    pub text_strong: Color32,
    /// Panel tab strips, doc-tab bar, dock header.
    pub tab_strip: Color32,
    /// Active document tab and active panel header.
    pub tab_active: Color32,
    /// Inactive and collapsed tabs.
    pub tab_inactive: Color32,
    /// Scrolled wells (layer list, swatch grid, font list).
    pub well: Color32,
    /// Light 1px top edge of buttons and panels.
    pub top_edge: Color32,
    /// Disabled button fill.
    pub disabled_button: Color32,
    /// Scrollbar track.
    pub scroll_track: Color32,
    /// Scrollbar thumb.
    pub scroll_thumb: Color32,
    /// Scrollbar thumb under the pointer.
    pub scroll_thumb_hover: Color32,
    /// Dropdown and context menu background.
    pub menu: Color32,
    /// Outline of secondary buttons and fields under the pointer.
    pub border_hover: Color32,
    /// Accent pressed (primary button held down).
    pub accent_active: Color32,
    /// Outline of secondary (outlined) buttons.
    pub button_border: Color32,
    /// Default Layer 1 selection colour and selected-anchor fill.
    pub selection: Color32,
    pub anchor_selected: Color32,
    /// Active item text in tool flyouts.
    pub flyout_active: Color32,
    /// Hint-bar / tab-bar heights etc. scale with this base font size.
    pub font_size: f32,
    /// Window Close button (custom title bar) when hovered, and its glyph there.
    pub caption_close: Color32,
    pub caption_close_text: Color32,
    /// What preview images mark (Flattener Preview highlights).
    pub highlight: Color32,
    /// The bleed outline around artboards (Document Setup → Bleed).
    pub bleed: Color32,
    /// An artboard's Show Center Mark and Show Cross Hairs (Artboard Options), drawn over its
    /// paper in every brightness.
    pub artboard_mark: Color32,
    /// Error marks (a missing linked file).
    pub error: Color32,
    /// Warning marks (a modified linked file).
    pub warning: Color32,
    /// Rotation gizmo axes, also labelled X, Y and Z.
    pub axis_x: Color32,
    pub axis_y: Color32,
    pub axis_z: Color32,
}

impl Tokens {
    /// The interface's tokens: palette A (Native Illustrator Dark) at every brightness.
    pub fn for_brightness(_b: Brightness) -> Self {
        use palette::{color as c, native};
        let hex = |s: u32| Color32::from_rgb((s >> 16) as u8, (s >> 8) as u8, s as u8);
        let bg = c(native::PANEL);
        let measure_bg = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 235);
        Tokens {
            dark: true,
            app_bar: c(native::FRAME),
            panel: bg,
            panel_darker: c(native::PASTEBOARD),
            window: c(native::MENU),
            window_panel: c(native::MENU),
            surface: c(native::FRAME),
            card: c(native::FRAME),
            card_hover: c(native::TAB_INACTIVE),
            input: c(native::INPUT),
            input_border: c(native::STROKE),
            border: c(native::STROKE),
            divider: c(native::DIVIDER),
            text: c(native::TEXT),
            text_dim: c(native::TEXT_DIM),
            text_disabled: c(native::STROKE),
            icon: c(native::ICON),
            hover: c(native::HOVER),
            tool_active: c(native::ACTIVE),
            accent: c(native::SELECT),
            accent_strong: c(native::PRIMARY),
            accent_hover: c(native::SELECT),
            accent_active: c(native::SELECT),
            row_selected: c(native::SELECT),
            pasteboard: c(native::PASTEBOARD),
            ruler: bg,
            ruler_tick: c(native::TEXT_DIM),
            // Canvas markers keep their own colours: they are drawn on the art, not as interface.
            smart_guide: hex(0xff3dfc),
            guide: hex(0x4affff),
            measure_bg,
            button: c(native::TAB_ACTIVE),
            radius: 4,
            check_box: c(native::SELECT),
            check_tick: c(native::TEXT),
            secondary_border: c(native::STROKE),
            text_strong: c(native::TEXT),
            tab_strip: c(native::TAB_INACTIVE),
            tab_active: c(native::TAB_ACTIVE),
            tab_inactive: c(native::TAB_INACTIVE),
            well: c(native::WELL),
            top_edge: c(native::TOP_EDGE),
            disabled_button: c(native::DISABLED_BUTTON),
            scroll_track: c(native::SCROLL_TRACK),
            scroll_thumb: c(native::SCROLL_THUMB),
            scroll_thumb_hover: c(native::SCROLL_THUMB_HOVER),
            menu: c(native::MENU),
            border_hover: c(native::STROKE),
            button_border: c(native::STROKE),
            selection: hex(0x4f80ff),
            anchor_selected: hex(0x3d82ff),
            flyout_active: c(native::SELECT),
            font_size: 13.0,
            caption_close: c(native::HOVER),
            caption_close_text: c(native::TEXT),
            highlight: hex(0xff3030),
            bleed: hex(0xf03030),
            artboard_mark: hex(0x808080),
            error: c(native::TEXT),
            warning: c(native::TEXT),
            axis_x: hex(0xef6058),
            axis_y: hex(0x45af63),
            axis_z: hex(0x378ef0),
        }
    }

    /// These tokens in palette B (Adobe Spectrum Dark): the Home screen and New Document window.
    pub fn spectrum(self) -> Self {
        use palette::{color as c, spectrum as s};
        let measure_bg = Color32::from_rgba_unmultiplied(
            c(s::SURFACE_1).r(),
            c(s::SURFACE_1).g(),
            c(s::SURFACE_1).b(),
            235,
        );
        Tokens {
            dark: true,
            app_bar: c(s::BACKGROUND),
            panel: c(s::SURFACE_1),
            panel_darker: c(s::BACKGROUND),
            window: c(s::SURFACE_2),
            window_panel: c(s::SURFACE_1),
            surface: c(s::SURFACE_1),
            card: c(s::SURFACE_2),
            card_hover: c(s::INACTIVE),
            input: c(s::SURFACE_2),
            input_border: c(s::BORDER),
            border: c(s::BORDER),
            divider: c(s::INACTIVE),
            text: c(s::TEXT),
            text_dim: c(s::TEXT_SECONDARY),
            text_disabled: c(s::ICON_DISABLED),
            icon: c(s::TEXT_HEADING),
            hover: c(s::BORDER),
            tool_active: c(s::INACTIVE),
            accent: c(s::ACCENT),
            accent_strong: c(s::ACCENT),
            accent_hover: c(s::ACCENT_HOVER),
            accent_active: c(s::ACCENT_ACTIVE),
            row_selected: c(s::ACCENT),
            pasteboard: c(s::BACKGROUND),
            ruler: c(s::SURFACE_1),
            ruler_tick: c(s::TEXT_SECONDARY),
            measure_bg,
            button: c(s::INACTIVE),
            check_box: c(s::ACCENT),
            check_tick: c(s::TEXT_HEADING),
            secondary_border: c(s::BORDER),
            text_strong: c(s::TEXT_HEADING),
            tab_strip: c(s::SURFACE_1),
            tab_active: c(s::SURFACE_2),
            tab_inactive: c(s::SURFACE_1),
            well: c(s::SURFACE_1),
            top_edge: c(s::ICON_DISABLED),
            disabled_button: c(s::INACTIVE),
            scroll_track: c(s::SURFACE_1),
            scroll_thumb: c(s::BORDER_HOVER),
            scroll_thumb_hover: c(s::ICON_DISABLED),
            menu: c(s::SURFACE_2),
            border_hover: c(s::BORDER_HOVER),
            button_border: c(s::BORDER),
            flyout_active: c(s::ACCENT),
            ..self
        }
    }

    /// The Classic colour scheme draws in palette A, on the Modern metrics.
    pub fn classic(b: Brightness) -> Self {
        Self::for_brightness(b)
    }

    /// The tokens for `b` in `scheme`, drawn in the interface palette.
    pub fn for_scheme(scheme: Scheme, b: Brightness, accent: Accent) -> Self {
        match scheme {
            Scheme::Modern => Self::for_brightness(b).with_accent(accent),
            Scheme::Classic => Self::classic(b),
        }
    }

    /// These tokens with `accent`: the accent, the buttons filled with it, the active item in
    /// flyouts and the selected rows, all in palette A's blues.
    pub fn with_accent(self, accent: Accent) -> Self {
        use palette::{color as c, native};
        let (a, strong) = accent.colors(self.dark);
        Tokens {
            accent: c(a),
            accent_strong: c(strong),
            accent_hover: c(accent.hover(self.dark)),
            accent_active: c(a),
            flyout_active: c(a),
            row_selected: c(native::SELECT),
            tool_active: c(native::ACTIVE),
            check_box: c(native::SELECT),
            check_tick: c(native::TEXT),
            ..self
        }
    }

    pub fn get(ctx: &egui::Context) -> Tokens {
        ctx.data(|d| d.get_temp::<Tokens>(egui::Id::NULL)).unwrap_or_else(|| Tokens::for_brightness(Brightness::default()))
    }
    pub fn cr(&self) -> CornerRadius {
        CornerRadius::same(self.radius)
    }
}

/// Runs `f` with palette B tokens in force (the Home screen, the New Document window), then puts
/// the previous tokens back.
pub fn with_spectrum<R>(ctx: &egui::Context, f: impl FnOnce() -> R) -> R {
    struct Restore<'a> {
        ctx: &'a egui::Context,
        prev: Tokens,
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            self.ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, self.prev));
        }
    }
    let prev = Tokens::get(ctx);
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, prev.spectrum()));
    let _restore = Restore { ctx, prev };
    f()
}

/// The toolbar, the panel dock and the icon rail are cards: `body` drawn on the panel colour with
/// soft corners, `margin` of the window's frame colour around it.
pub fn card<R>(ui: &mut egui::Ui, t: &Tokens, margin: egui::Margin, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(t.app_bar)
        .inner_margin(margin)
        .show(ui, |ui| {
            egui::Frame::NONE
                .fill(t.panel)
                .corner_radius(CARD_RADIUS)
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    body(ui)
                })
                .inner
        })
        .inner
}

/// The corner radius of [`card`]s and floating windows.
pub const CARD_RADIUS: u8 = 8;

/// Selected text in the text fields `ui` draws from here on is in the strong text colour. egui
/// paints it in the selection stroke's colour, the accent, which is hard to read on the selection's
/// accent tint (#1465). For fields that draw their own frame: egui's frame takes its focus ring from
/// the same stroke.
pub fn strong_selected_text(ui: &mut egui::Ui) {
    ui.visuals_mut().selection.stroke.color = Tokens::get(ui.ctx()).text_strong;
}

pub const FONT_UI: &str = "ui";
pub const FONT_UI_SEMIBOLD: &str = "ui-semibold";
pub const FONT_MONO: &str = "mono";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_UI_SEMIBOLD.into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_MONO.into()))
}

/// Installs the interface's fonts and binds the families the panels and dialogs draw in
/// ([`FONT_UI`], [`FONT_UI_SEMIBOLD`], [`FONT_MONO`]). egui 0.37 only bundles its own faces when
/// its `default_fonts` feature is on (this crate enables it); without any face a family lays out
/// tofu, and the `egui_kittest` harness alone panics on a missing glyph. Every context that shows
/// these families needs this once: [`crate::VectorcraftApp::ui`] calls it on its first pass, and
/// an embedder that draws the panels or dialogs without it calls it when it makes the context. It
/// replaces the context's font definitions: add other fonts after it, or keep these families in
/// definitions of one's own. Without the `interface-fonts` feature the families are egui's built-in
/// fonts (and craft-fonts' faces in a build with them), which lack some symbols the panels show
/// (→ ▾ ● ✓).
pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(interface_fonts());
}

/// The definitions [`install_fonts`] installs. [`crate::VectorcraftApp::ui`] keeps them to tell
/// whether egui applied them at once or deferred them to the next pass (it must not take input
/// or draw with fallback metrics while they are pending).
pub fn interface_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let (ui, semi, mono) = interface_faces(&mut fonts);
    let stack = |fonts: &FontDefinitions, family: FontFamily| fonts.families.get(&family).cloned().unwrap_or_default();
    let (fallback, monospace) = (stack(&fonts, FontFamily::Proportional), stack(&fonts, FontFamily::Monospace));
    // Without its own monospace face, `mono` is egui's; with it, the face falls back to the text's.
    let mono_fallback = if mono.is_empty() { monospace } else { fallback.clone() };
    let family =
        |faces: Vec<&str>, fallback: &[String]| -> Vec<String> { faces.into_iter().map(str::to_owned).chain(fallback.iter().cloned()).collect() };
    fonts.families.insert(FontFamily::Proportional, family(ui.clone(), &fallback));
    fonts.families.insert(FontFamily::Name(FONT_UI_SEMIBOLD.into()), family(semi, &fallback));
    fonts.families.insert(FontFamily::Name(FONT_UI.into()), family(ui, &fallback));
    fonts.families.insert(FontFamily::Name(FONT_MONO.into()), family(mono, &mono_fallback));
    add_craft_fonts(&mut fonts);
    fonts
}

/// The interface's own faces, added to `fonts`: the names of the regular, semibold and monospace
/// faces that head their families, in order.
#[cfg(feature = "interface-fonts")]
fn interface_faces(fonts: &mut FontDefinitions) -> (Vec<&'static str>, Vec<&'static str>, Vec<&'static str>) {
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(fonts, "SourceSans3", include_bytes!("../../../assets/fonts/SourceSans3-Regular.ttf"));
    // Inter is drawn a little smaller than its size: its letters are wider than Source Sans's, and
    // the panels are laid out for those.
    let inter =
        |bytes: &'static [u8]| Arc::new(FontData::from_static(bytes).tweak(egui::epaint::text::FontTweak { scale: 0.92, ..Default::default() }));
    fonts.font_data.insert("Inter".to_owned(), inter(include_bytes!("../../../assets/fonts/Inter-Regular.ttf")));
    fonts.font_data.insert("Inter-SemiBold".to_owned(), inter(include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf")));
    add(fonts, "SourceSans3-Semibold", include_bytes!("../../../assets/fonts/SourceSans3-Semibold.ttf"));
    add(fonts, "JetBrainsMono", include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"));
    (vec!["Inter", "SourceSans3"], vec!["Inter-SemiBold", "SourceSans3-Semibold"], vec!["JetBrainsMono"])
}

/// Without the `interface-fonts` feature the interface has no faces of its own: every family is egui's.
#[cfg(not(feature = "interface-fonts"))]
fn interface_faces(_fonts: &mut FontDefinitions) -> (Vec<&'static str>, Vec<&'static str>, Vec<&'static str>) {
    (Vec::new(), Vec::new(), Vec::new())
}

/// The egui name of a craft-fonts face.
pub(crate) fn craft_font_name(f: &vectorcraft_text::CraftFont) -> String {
    format!("craft-fonts {} {}", f.family, f.style)
}

/// The Japanese and Georgian craft-fonts faces (when built with `CRAFT_FONTS_DIR`) as fallbacks at
/// the end of every family, after the app's own fonts and before the installed fonts `ui_fonts`
/// adds: BIZ UDPGothic first (bold first in the semibold family), then the Mincho faces, then Noto
/// Sans Georgian.
fn add_craft_fonts(fonts: &mut FontDefinitions) {
    for f in vectorcraft_text::CRAFT_FONTS.iter().filter(|f| f.is_japanese() || f.is_georgian()) {
        fonts.font_data.insert(craft_font_name(f), Arc::new(FontData::from_static(f.bytes)));
    }
    for (family, stack) in fonts.families.iter_mut() {
        let bold = *family == FontFamily::Name(FONT_UI_SEMIBOLD.into());
        stack.extend(vectorcraft_text::craft_fonts::japanese_ui_fonts(bold).into_iter().map(craft_font_name));
        stack.extend(vectorcraft_text::craft_fonts::georgian_ui_fonts().into_iter().map(craft_font_name));
    }
}

/// Apply tokens to egui's global style.
pub fn apply(ctx: &egui::Context, b: Brightness) {
    apply_with(ctx, b, Accent::default(), Scheme::default());
}

/// [`apply`] with an accent colour and colour scheme.
pub fn apply_with(ctx: &egui::Context, b: Brightness, accent: Accent, scheme: Scheme) {
    let t = Tokens::for_scheme(scheme, b, accent);
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, t));
    // egui keeps a style for each system theme and by default follows the system's setting. The
    // chosen brightness sets egui's theme, so these colors stay in force when the system's setting
    // differs or changes. A change of theme starts from the current style, which keeps settings
    // such as the tool tip delay.
    let theme = if t.dark { egui::Theme::Dark } else { egui::Theme::Light };
    if ctx.theme() != theme {
        ctx.set_style_of(theme, ctx.global_style());
    }
    ctx.set_theme(theme);
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.panel;
    v.window_fill = t.window;
    v.extreme_bg_color = t.input;
    v.faint_bg_color = t.panel_darker;
    v.window_stroke = Stroke::new(1.0, t.divider);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = t.accent;
    v.selection.stroke = Stroke::new(1.0, t.text_strong);
    v.hyperlink_color = t.accent;
    v.override_text_color = Some(t.text);
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 120 } else { 60 }) };
    v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if t.dark { 140 } else { 70 }) };
    let w = &mut v.widgets;
    craft_ui::theme::WidgetPalette { noninteractive: t.panel, inactive: t.button, hovered: t.hover, active: t.panel, open: t.hover }.apply_to(
        w,
        t.cr(),
        Stroke::new(1.0, t.text),
    );
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.divider);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_disabled);
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_stroke = Stroke::NONE;
    w.active.bg_stroke = Stroke::new(1.0, t.accent);
    w.open.bg_stroke = Stroke::NONE;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 5.0);
        s.spacing.button_padding = egui::vec2(6.0, 2.0);
        s.spacing.interact_size = egui::vec2(24.0, 24.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.slider_width = 120.0;
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, FontId::new(15.0, FontFamily::Name(FONT_UI_SEMIBOLD.into()))),
            (TextStyle::Monospace, FontId::new(11.5, FontFamily::Name(FONT_MONO.into()))),
        ]
        .into();
        s.animation_time = 0.08;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_roundtrip() {
        for b in Brightness::ALL {
            assert_eq!(Brightness::parse(b.id()), Some(b));
            assert_eq!(Brightness::parse(b.label()), Some(b));
        }
        // Every brightness draws the interface's dark palette.
        let (dark, light) = (Tokens::for_brightness(Brightness::Dark), Tokens::for_brightness(Brightness::Light));
        assert!(light.dark);
        assert_eq!(dark.panel, light.panel);
    }

    /// #1662: a slider's rail (`button_border`, see `widgets::slider`) stands out from the panel
    /// in every brightness.
    #[test]
    fn slider_rails_show_on_every_panel() {
        for b in Brightness::ALL {
            for scheme in Scheme::ALL {
                let t = Tokens::for_scheme(scheme, b, Accent::default());
                let gap = (i32::from(t.button_border.r()) - i32::from(t.panel.r())).abs();
                assert!(gap >= 24, "{scheme:?} {b:?}: rail {:?} on panel {:?}", t.button_border, t.panel);
            }
        }
    }

    /// The interface is drawn in the colours of palette A (Native Illustrator Dark).
    #[test]
    fn the_default_theme_is_palette_a() {
        use palette::{color as c, native};
        let t = Tokens::for_scheme(Scheme::Modern, Brightness::default(), Accent::default());
        for (name, got, want) in [
            ("app_bar", t.app_bar, native::FRAME),
            ("panel", t.panel, native::PANEL),
            ("window", t.window, native::MENU),
            ("menu", t.menu, native::MENU),
            ("tab_active", t.tab_active, native::TAB_ACTIVE),
            ("tab_inactive", t.tab_inactive, native::TAB_INACTIVE),
            ("pasteboard", t.pasteboard, native::PASTEBOARD),
            ("well", t.well, native::WELL),
            ("input", t.input, native::INPUT),
            ("input_border", t.input_border, native::STROKE),
            ("divider", t.divider, native::DIVIDER),
            ("text", t.text, native::TEXT),
            ("text_dim", t.text_dim, native::TEXT_DIM),
            ("text_disabled", t.text_disabled, native::STROKE),
            ("icon", t.icon, native::ICON),
            ("hover", t.hover, native::HOVER),
            ("tool_active", t.tool_active, native::ACTIVE),
            ("accent", t.accent, native::SELECT),
            ("accent_strong", t.accent_strong, native::PRIMARY),
            ("row_selected", t.row_selected, native::SELECT),
            ("button", t.button, native::TAB_ACTIVE),
            ("button_border", t.button_border, native::STROKE),
            ("check_box", t.check_box, native::SELECT),
            ("check_tick", t.check_tick, native::TEXT),
            ("text_strong", t.text_strong, native::TEXT),
        ] {
            assert_eq!(got, c(want), "{name}");
        }
        // The dialogs sit on the frame colour, apart from the panels behind them.
        assert_ne!(t.surface, t.panel);
        assert_ne!(t.accent, t.accent_strong, "the accent and the primary button blues differ");
    }

    /// The Home screen and New Document window draw in palette B (Adobe Spectrum Dark).
    #[test]
    fn spectrum_tokens_are_palette_b() {
        use palette::{color as c, spectrum as s};
        let t = Tokens::for_brightness(Brightness::default()).spectrum();
        for (name, got, want) in [
            ("app_bar", t.app_bar, s::BACKGROUND),
            ("panel", t.panel, s::SURFACE_1),
            ("card", t.card, s::SURFACE_2),
            ("button", t.button, s::INACTIVE),
            ("border", t.border, s::BORDER),
            ("input", t.input, s::SURFACE_2),
            ("input_border", t.input_border, s::BORDER),
            ("text", t.text, s::TEXT),
            ("text_dim", t.text_dim, s::TEXT_SECONDARY),
            ("text_strong", t.text_strong, s::TEXT_HEADING),
            ("accent", t.accent, s::ACCENT),
            ("accent_strong", t.accent_strong, s::ACCENT),
            ("accent_hover", t.accent_hover, s::ACCENT_HOVER),
            ("accent_active", t.accent_active, s::ACCENT_ACTIVE),
            ("check_box", t.check_box, s::ACCENT),
            ("border_hover", t.border_hover, s::BORDER_HOVER),
        ] {
            assert_eq!(got, c(want), "{name}");
        }
    }

    /// Classic keeps the Modern corners and draws in palette A.
    #[test]
    fn classic_scheme_keeps_the_corners_and_the_palette() {
        use palette::{color as c, native};
        for b in Brightness::ALL {
            let (modern, classic) = (Tokens::for_brightness(b), Tokens::for_scheme(Scheme::Classic, b, Accent::Pink));
            assert_eq!(classic.radius, modern.radius);
            assert_eq!(classic.dark, modern.dark, "{b:?}");
            assert_eq!(classic.accent, c(native::SELECT));
            assert_eq!(classic.accent_strong, c(native::PRIMARY));
            assert_eq!(Scheme::parse(Scheme::Classic.id()), Some(Scheme::Classic));
        }
    }

    /// #3818: the brightness chosen in Preferences stays in force when the system's light or dark
    /// setting differs from it or changes while the app runs. Tool tips keep the theme's panel fill
    /// and text color instead of egui's own white box and gray text.
    #[test]
    fn the_theme_holds_whatever_the_system_theme() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0));
        for b in Brightness::ALL {
            for scheme in Scheme::ALL {
                for (first, then) in [(egui::Theme::Dark, egui::Theme::Light), (egui::Theme::Light, egui::Theme::Dark)] {
                    let t = Tokens::for_scheme(scheme, b, Accent::default());
                    let ctx = egui::Context::default();
                    let mut time = 0.0;
                    let mut tip = None;
                    for i in 0..5 {
                        time += 0.5;
                        let system_theme = Some(if i == 0 { first } else { then });
                        let events = if i == 1 { vec![egui::Event::PointerMoved(egui::pos2(30.0, 15.0))] } else { vec![] };
                        let input = egui::RawInput { time: Some(time), screen_rect: Some(screen), events, system_theme, ..Default::default() };
                        let mut out = ctx.run_ui(input, |ui| {
                            if i == 0 {
                                apply_with(ui.ctx(), b, Accent::default(), scheme);
                                ui.ctx().global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
                            }
                            ui.button("Hover me").on_hover_text("Tip text");
                        });
                        out.textures_delta.clear();
                        // The tool tip's text color, and the fill of the box drawn behind it.
                        let mut shapes: Vec<&egui::Shape> = Vec::new();
                        let mut open: Vec<&egui::Shape> = out.shapes.iter().rev().map(|c| &c.shape).collect();
                        while let Some(shape) = open.pop() {
                            match shape {
                                egui::Shape::Vec(inner) => open.extend(inner.iter().rev()),
                                shape => shapes.push(shape),
                            }
                        }
                        tip = shapes.iter().enumerate().find_map(|(n, shape)| match shape {
                            egui::Shape::Text(s) if s.galley.text() == "Tip text" => {
                                let fill = shapes[..n].iter().rev().find_map(|behind| match behind {
                                    egui::Shape::Rect(r) if r.rect.contains(s.pos) && r.fill.a() > 0 => Some(r.fill),
                                    _ => None,
                                });
                                Some((s.fallback_color, fill))
                            }
                            _ => None,
                        });
                    }
                    let v = ctx.global_style().visuals.clone();
                    let what = format!("{scheme:?} {b:?}, system {first:?} then {then:?}");
                    assert_eq!((v.window_fill, v.override_text_color), (t.window, Some(t.text)), "{what}");
                    assert_eq!(tip, Some((t.text, Some(t.window))), "{what}: the tool tip's text and box");
                    assert!(contrast(t.text, t.window) >= 4.5, "{what}: the tool tip's text against its box, {}", contrast(t.text, t.window));
                }
            }
        }
    }

    /// The contrast ratio of two opaque colors, from 1 (the same) to 21 (black on white), as WCAG 2
    /// defines it.
    fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
        let luminance = |c: egui::Color32| {
            let channel = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Changing brightness keeps the interface settings made after the theme was applied, such as
    /// General › Show Tool Tips' delay.
    #[test]
    fn changing_brightness_keeps_other_interface_settings() {
        let ctx = egui::Context::default();
        apply(&ctx, Brightness::Dark);
        ctx.global_style_mut(|s| s.interaction.tooltip_delay = f32::INFINITY);
        apply(&ctx, Brightness::Light);
        assert_eq!(ctx.global_style().interaction.tooltip_delay, f32::INFINITY);
        assert_eq!(ctx.global_style().visuals.window_fill, Tokens::for_brightness(Brightness::Light).window);
    }
}
