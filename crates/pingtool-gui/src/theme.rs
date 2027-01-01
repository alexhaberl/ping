//! Theme tokens: surface, text, border, and accent colors, spacing, radii, and row heights.
//!
//! This module is the only place with a style value that is not a state look (ADR-011).
//! The state colors and shapes are in `semantics.rs` (ADR-009). This module has no state
//! color.

use egui::{Color32, CornerRadius, Margin, Stroke, Theme, ThemePreference, Visuals};
use pingtool_core::model::{Density, ThemeMode};

/// The colors of one theme.
pub struct Palette {
    /// Background of the central area.
    pub app_bg: Color32,
    /// Background of the panels and windows.
    pub panel: Color32,
    /// Background of the table header.
    pub header: Color32,
    /// Background of every second row.
    pub alt_row: Color32,
    /// Background of a row or a widget under the pointer.
    pub hover: Color32,
    /// Background of a selected row.
    pub selected: Color32,
    /// Lines and frames.
    pub border: Color32,
    /// Primary text.
    pub text: Color32,
    /// Muted text, for example a zero counter.
    pub text_muted: Color32,
    /// Selection frames, links, and focus. Not a state color.
    pub accent: Color32,
    /// Bars of replies in the "Last 30" column. Muted, and not the `UP` color.
    pub spark: Color32,
    /// Background of a dialog: a little lighter than the panels, so it stands out.
    pub raised: Color32,
    /// Text on an accent fill, for example on the primary button of a dialog.
    pub on_accent: Color32,
}

/// The dark theme.
pub const DARK: Palette = Palette {
    app_bg: Color32::from_rgb(0x17, 0x1A, 0x1E),
    panel: Color32::from_rgb(0x1D, 0x21, 0x27),
    header: Color32::from_rgb(0x26, 0x2B, 0x33),
    alt_row: Color32::from_rgb(0x20, 0x25, 0x2B),
    hover: Color32::from_rgb(0x2A, 0x31, 0x3A),
    selected: Color32::from_rgb(0x29, 0x3A, 0x4D),
    border: Color32::from_rgb(0x30, 0x37, 0x40),
    text: Color32::from_rgb(0xDC, 0xE2, 0xE9),
    text_muted: Color32::from_rgb(0x77, 0x83, 0x91),
    accent: Color32::from_rgb(0x60, 0x9C, 0xDE),
    spark: Color32::from_rgb(0x5E, 0x8C, 0x93),
    raised: Color32::from_rgb(0x23, 0x28, 0x2F),
    on_accent: Color32::from_rgb(0x0E, 0x14, 0x1B),
};

/// The light theme.
pub const LIGHT: Palette = Palette {
    app_bg: Color32::from_rgb(0xF4, 0xF6, 0xF8),
    panel: Color32::from_rgb(0xFA, 0xFB, 0xFC),
    header: Color32::from_rgb(0xE9, 0xED, 0xF1),
    alt_row: Color32::from_rgb(0xEF, 0xF2, 0xF5),
    hover: Color32::from_rgb(0xE2, 0xE8, 0xEF),
    selected: Color32::from_rgb(0xD3, 0xE3, 0xF5),
    border: Color32::from_rgb(0xD5, 0xDB, 0xE2),
    text: Color32::from_rgb(0x1E, 0x25, 0x2D),
    text_muted: Color32::from_rgb(0x6B, 0x74, 0x80),
    accent: Color32::from_rgb(0x2F, 0x6F, 0xB5),
    spark: Color32::from_rgb(0x6A, 0x8C, 0x92),
    raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
};

/// Returns the palette of the dark or the light theme.
pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

/// Blue of the logo (`packaging/pingtool.svg`): the arc and the center dot. No state uses
/// it.
pub const ICON: [u8; 3] = [0x36, 0x78, 0xF5];
/// Teal of the logo: the dot in the gap of the arc. It is only in the logo, never in the
/// interface, so it cannot be mistaken for the `UP` color.
pub const ICON_DOT: [u8; 3] = [0x36, 0xD6, 0xB0];

/// Corner radius of buttons, fields, and frames.
pub const RADIUS: u8 = 4;
/// Corner radius of small items, for example a summary item.
pub const RADIUS_SMALL: u8 = 3;
/// Width of a normal line.
pub const STROKE: f32 = 1.0;
/// Width of a frame that must attract attention, for example the STALE banner.
pub const STROKE_STRONG: f32 = 2.0;
/// Inner margin of a notice or the undo bar.
pub const MARGIN_NOTICE: i8 = 4;
/// Inner margin of the STALE banner.
pub const MARGIN_BANNER: i8 = 6;
/// Inner margin of a summary item.
pub const MARGIN_SUMMARY: Margin = Margin::symmetric(6, 2);
/// Space between the shape and the label of a state.
pub const GAP_SHAPE: f32 = 5.0;
/// Space between two rows of the top panel.
pub const GAP_ROWS: f32 = 2.0;
/// Width of the add field.
pub const WIDTH_ADD: f32 = 300.0;
/// Width of the filter field.
pub const WIDTH_FILTER: f32 = 260.0;
/// Width of the detail panel at the start.
pub const WIDTH_DETAIL: f32 = 320.0;
/// Width of the file picker.
pub const WIDTH_PICKER: f32 = 640.0;
/// Height of the list of the file picker.
pub const HEIGHT_PICKER_LIST: f32 = 320.0;
/// Height of the open event panel at the start.
pub const HEIGHT_EVENTS: f32 = 160.0;
/// Smallest width of the detail panel.
pub const WIDTH_DETAIL_MIN: f32 = 240.0;
/// Corner radius of a dialog.
pub const RADIUS_DIALOG: u8 = 7;
/// Height of the dialog header: icon, title, and close button.
pub const HEIGHT_DIALOG_HEADER: f32 = 38.0;
/// Inner margin of the dialog body and footer.
pub const MARGIN_DIALOG: i8 = 12;
/// Height of a text field or a button in a dialog.
pub const HEIGHT_INPUT: f32 = 26.0;
/// Width of a number field in a dialog.
pub const WIDTH_NUMBER: f32 = 114.0;
/// Width of the label column of a dialog form. All sections use it, so they line up.
pub const WIDTH_LABEL: f32 = 230.0;
/// Width of the settings dialog.
pub const WIDTH_SETTINGS: f32 = 560.0;
/// Width of the add dialog.
pub const WIDTH_ADD_DIALOG: f32 = 580.0;
/// Width of the edit dialog.
pub const WIDTH_EDIT_DIALOG: f32 = 520.0;
/// Width of a message dialog: the import report and the start error.
pub const WIDTH_MESSAGE: f32 = 620.0;
/// Highest body height of a dialog. A smaller window gives a smaller body.
pub const HEIGHT_DIALOG_BODY: f32 = 520.0;

/// Returns the shadow of a dialog: small and soft.
pub fn dialog_shadow() -> egui::Shadow {
    egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(60),
    }
}

/// Returns the color that dims the application behind a dialog.
pub fn backdrop() -> Color32 {
    Color32::from_black_alpha(110)
}

/// Opacity factor of an item without value, for example a summary item with count 0.
pub const DIM: f32 = 0.35;

/// Returns the row height of the table for `density`, in points.
///
/// The row is never lower than the text plus 2 points, so a large font still fits.
pub fn row_height(density: Density, text_height: f32) -> f32 {
    let token = match density {
        Density::Compact => 20.0,
        Density::Normal => 23.0,
        Density::Comfortable => 27.0,
    };
    f32::max(token, text_height + 2.0)
}

/// Returns the egui visuals of the dark or the light theme.
pub fn visuals(dark: bool) -> Visuals {
    let p = palette(dark);
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    #[cfg(target_os = "macos")]
    {
        // Rasterize each glyph once per size instead of up to four horizontal
        // offsets on the first frame. Keep font hinting and display scaling.
        v.text_options.subpixel_binning = false;
    }
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.extreme_bg_color = p.app_bg;
    v.faint_bg_color = p.alt_row;
    v.code_bg_color = p.header;
    v.hyperlink_color = p.accent;
    v.override_text_color = None;
    v.weak_text_color = Some(p.text_muted);
    v.window_stroke = Stroke::new(STROKE, p.border);
    v.window_corner_radius = CornerRadius::same(RADIUS + 1);
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    v.selection.bg_fill = p.selected;
    v.selection.stroke = Stroke::new(1.5, p.accent);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(STROKE, p.border);
    w.noninteractive.fg_stroke = Stroke::new(STROKE, p.text);
    w.inactive.fg_stroke = Stroke::new(STROKE, p.text);
    w.inactive.weak_bg_fill = p.header;
    w.inactive.bg_fill = p.header;
    // A subtle frame, so that text fields and check boxes show on every background.
    w.inactive.bg_stroke = Stroke::new(STROKE, p.border);
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(STROKE, p.border);
    w.hovered.fg_stroke = Stroke::new(1.5, p.text);
    w.active.bg_stroke = Stroke::new(STROKE, p.accent);
    for widget in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        widget.corner_radius = CornerRadius::same(RADIUS);
    }
    v
}

/// Gives the tokens to egui and selects the theme of `mode`.
///
/// Call it at the start and after a change of `mode`. egui keeps one style per theme, so a
/// change of the system theme needs no call.
pub fn apply(ctx: &egui::Context, mode: ThemeMode) {
    ctx.set_visuals_of(Theme::Dark, visuals(true));
    ctx.set_visuals_of(Theme::Light, visuals(false));
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 3.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
    });
    ctx.set_theme(preference(mode));
}

/// Returns the egui theme preference of `mode`.
pub fn preference(mode: ThemeMode) -> ThemePreference {
    match mode {
        ThemeMode::System => ThemePreference::System,
        ThemeMode::Light => ThemePreference::Light,
        ThemeMode::Dark => ThemePreference::Dark,
    }
}

/// Returns the text of `mode` for menus.
pub fn theme_text(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::System => "System",
        ThemeMode::Light => "Light",
        ThemeMode::Dark => "Dark",
    }
}

/// Returns the text of `density` for menus.
pub fn density_text(density: Density) -> &'static str {
    match density {
        Density::Compact => "Compact",
        Density::Normal => "Normal",
        Density::Comfortable => "Comfortable",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_heights_follow_the_density_and_fit_the_text() {
        assert_eq!(row_height(Density::Compact, 14.0), 20.0);
        assert_eq!(row_height(Density::Normal, 14.0), 23.0);
        assert_eq!(row_height(Density::Comfortable, 14.0), 27.0);
        assert_eq!(row_height(Density::Compact, 30.0), 32.0);
    }

    #[test]
    fn the_palettes_use_no_state_color() {
        use pingtool_core::State;
        for dark in [false, true] {
            let p = palette(dark);
            let tokens = [
                p.app_bg,
                p.panel,
                p.header,
                p.alt_row,
                p.hover,
                p.selected,
                p.border,
                p.text,
                p.text_muted,
                p.accent,
                p.spark,
                p.raised,
                p.on_accent,
            ];
            for state in State::ALL {
                let color = crate::semantics::color(state, dark);
                assert!(!tokens.contains(&color), "{state:?} color in the palette");
            }
        }
    }

    /// ADR-009 and ADR-011: color literals are only in theme.rs and semantics.rs.
    #[test]
    fn no_other_module_has_a_color_literal() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let literals = [
            "Color32::from_rgb(",
            "Color32::from_gray(",
            "Color32::from_hex(",
        ];
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            if name == "theme.rs" || name == "semantics.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for literal in literals {
                assert!(!text.contains(literal), "{name} contains {literal}");
            }
        }
    }

    #[test]
    fn apply_selects_the_theme() {
        let ctx = egui::Context::default();
        apply(&ctx, ThemeMode::Dark);
        assert_eq!(ctx.theme(), Theme::Dark);
        assert_eq!(ctx.style_of(Theme::Dark).visuals.panel_fill, DARK.panel);
        apply(&ctx, ThemeMode::Light);
        assert_eq!(ctx.theme(), Theme::Light);
        assert_eq!(ctx.style_of(Theme::Light).visuals.panel_fill, LIGHT.panel);
    }
}
