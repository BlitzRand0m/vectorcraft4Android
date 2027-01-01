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

/// The interface palette: the only colours the interface is drawn with.
pub mod palette {
    use egui::Color32;

    /// #303031: the base dark background of the app, panels, menu bar, fields and pressed toggles.
    pub const BACKGROUND: u32 = 0x303031;
    /// #686868: the Preferences and New Document windows, secondary surfaces, dividers, outlines.
    pub const SURFACE: u32 = 0x686868;
    /// #366cb3: primary buttons, selected outlines and the orientation icons.
    pub const PRIMARY: u32 = 0x366cb3;
    /// #518ecb: selected text, active tabs and hover/focus accents.
    pub const ACCENT: u32 = 0x518ecb;
    /// #51667c: the selected settings section and selected rows.
    pub const SELECTED: u32 = 0x51667c;
    /// #c8c7c7: light text, headings, icons, check marks and focus outlines.
    pub const LIGHT: u32 = 0xc8c7c7;

    /// The palette colour `hex` as an egui colour.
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
        (palette::ACCENT, palette::PRIMARY)
    }
    /// The accent's colour under the pointer.
    fn hover(self, _dark: bool) -> u32 {
        palette::ACCENT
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
    /// Fill of floating windows (menus, tool tips):
    /// the dark start screen and background of the palette.
    pub window: Color32,
    /// The palette's surface (#686868): the Preferences and New Document windows and the block of
    /// quick-start presets on the Home screen.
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
    /// The accent under the pointer (the default theme's blue darkens: #1473E6 → #0D66D0).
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
    /// The interface's tokens: the palette's dark colours at every brightness.
    pub fn for_brightness(_b: Brightness) -> Self {
        use palette::{ACCENT, BACKGROUND, LIGHT, PRIMARY, SELECTED, SURFACE, color as c};
        let hex = |s: u32| Color32::from_rgb((s >> 16) as u8, (s >> 8) as u8, s as u8);
        let bg = c(BACKGROUND);
        let measure_bg = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 235);
        Tokens {
            dark: true,
            app_bar: bg,
            panel: bg,
            panel_darker: bg,
            window: bg,
            window_panel: c(SURFACE),
            surface: c(SURFACE),
            card: bg,
            card_hover: c(SELECTED),
            input: bg,
            input_border: c(SURFACE),
            border: c(SURFACE),
            divider: c(SURFACE),
            text: c(LIGHT),
            text_dim: c(LIGHT),
            text_disabled: c(SURFACE),
            icon: c(LIGHT),
            hover: c(SELECTED),
            tool_active: c(SELECTED),
            accent: c(ACCENT),
            accent_strong: c(PRIMARY),
            accent_hover: c(ACCENT),
            row_selected: c(SELECTED),
            pasteboard: bg,
            ruler: bg,
            ruler_tick: c(LIGHT),
            // Canvas markers keep their own colours: they are drawn on the art, not as interface.
            smart_guide: hex(0xff3dfc),
            guide: hex(0x4affff),
            measure_bg,
            button: bg,
            radius: 4,
            check_box: bg,
            check_tick: c(LIGHT),
            secondary_border: c(SURFACE),
            text_strong: c(LIGHT),
            tab_strip: bg,
            button_border: c(SURFACE),
            selection: hex(0x4f80ff),
            anchor_selected: hex(0x3d82ff),
            flyout_active: c(ACCENT),
            font_size: 13.0,
            caption_close: c(SELECTED),
            caption_close_text: c(LIGHT),
            highlight: hex(0xff3030),
            bleed: hex(0xf03030),
            artboard_mark: hex(0x808080),
            error: c(LIGHT),
            warning: c(LIGHT),
            axis_x: hex(0xef6058),
            axis_y: hex(0x45af63),
            axis_z: hex(0x378ef0),
        }
    }

    /// The Classic colour scheme draws in the same interface palette, on the Modern metrics.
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
    /// flyouts and the selected rows, all in the interface palette's blues.
    pub fn with_accent(self, accent: Accent) -> Self {
        use palette::{BACKGROUND, LIGHT, SELECTED, color as c};
        let (a, strong) = accent.colors(self.dark);
        Tokens {
            accent: c(a),
            accent_strong: c(strong),
            accent_hover: c(accent.hover(self.dark)),
            flyout_active: c(a),
            row_selected: c(SELECTED),
            tool_active: c(SELECTED),
            check_box: c(BACKGROUND),
            check_tick: c(LIGHT),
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
    v.window_stroke = Stroke::new(1.0, t.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = palette::color(palette::ACCENT);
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
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_stroke = Stroke::new(1.0, t.input_border);
    w.active.bg_stroke = Stroke::new(1.0, t.accent);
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

    /// The interface is drawn in the six colours of [`palette`]: the dark background, the dialog
    /// surface, the primary blue, the accent blue, the selected-row blue-grey and the light grey.
    #[test]
    fn the_default_theme_is_the_interface_palette() {
        use palette::{ACCENT, BACKGROUND, LIGHT, PRIMARY, SELECTED, SURFACE, color as c};
        let t = Tokens::for_scheme(Scheme::Modern, Brightness::default(), Accent::default());
        for (name, got, want) in [
            ("app_bar", t.app_bar, BACKGROUND),
            ("panel", t.panel, BACKGROUND),
            ("window", t.window, BACKGROUND),
            ("surface", t.surface, SURFACE),
            ("input", t.input, BACKGROUND),
            ("input_border", t.input_border, SURFACE),
            ("divider", t.divider, SURFACE),
            ("text", t.text, LIGHT),
            ("icon", t.icon, LIGHT),
            ("hover", t.hover, SELECTED),
            ("tool_active", t.tool_active, SELECTED),
            ("accent", t.accent, ACCENT),
            ("accent_strong", t.accent_strong, PRIMARY),
            ("row_selected", t.row_selected, SELECTED),
            ("button", t.button, BACKGROUND),
            ("button_border", t.button_border, SURFACE),
            ("check_box", t.check_box, BACKGROUND),
            ("check_tick", t.check_tick, LIGHT),
            ("text_strong", t.text_strong, LIGHT),
        ] {
            assert_eq!(got, c(want), "{name}");
        }
        // The dialogs sit on the surface colour, apart from the dark panels behind them.
        assert_ne!(t.surface, t.panel);
        assert_ne!(t.accent, t.accent_strong, "the accent and the primary button blues differ");
    }

    /// Classic keeps the Modern corners and draws in the same interface palette.
    #[test]
    fn classic_scheme_keeps_the_corners_and_the_palette() {
        use palette::{ACCENT, PRIMARY, color as c};
        for b in Brightness::ALL {
            let (modern, classic) = (Tokens::for_brightness(b), Tokens::for_scheme(Scheme::Classic, b, Accent::Pink));
            assert_eq!(classic.radius, modern.radius);
            assert_eq!(classic.dark, modern.dark, "{b:?}");
            assert_eq!(classic.accent, c(ACCENT));
            assert_eq!(classic.accent_strong, c(PRIMARY));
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
