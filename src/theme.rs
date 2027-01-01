use std::collections::BTreeMap;

use eframe::egui::{
    self,
    text::{LayoutJob, TextFormat},
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
};

use crate::gmd_core::DECODING_ERROR_PLACEHOLDER;
use crate::qa::{count_inline_tags, scan_inline_tags};

/// Strict 4px spacing scale (4 / 8 / 12 / 16px).
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;

pub const MENU_BAR_HEIGHT: f32 = 28.0;
pub const ACTION_BAR_HEIGHT: f32 = 40.0;
pub const STATUS_BAR_HEIGHT: f32 = 28.0;
pub const TABLE_ROW_HEIGHT: f32 = 40.0;

/// Controls how inline markup/control tags are highlighted for Source vs Target.
#[derive(Debug, Clone, Copy)]
pub enum TagRenderMode<'a> {
    Source,
    Target { source: &'a str },
}

/// Semantic dark-first design tokens tuned for WCAG AA contrast (>= 4.5:1 text, >= 3:1 borders).
#[derive(Debug, Clone, Copy)]
pub struct StudioPalette {
    pub bg_canvas: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_popup: Color32,
    pub bg_input: Color32,
    pub bg_row_alt: Color32,
    pub bg_row_selected: Color32,
    pub bg_row_edited: Color32,
    pub bg_row_hover: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub text_on_selected: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub btn_primary_bg: Color32,
    pub btn_primary_fg: Color32,
    // Semantic indicators (WCAG AA on dark surfaces)
    pub ok: Color32,
    pub edited: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub error_bg: Color32,
    // High-contrast inline tag chip palettes (distinct Source vs Target valid vs altered/extra)
    pub tag_src_fg: Color32,
    pub tag_src_bg: Color32,
    pub tag_tgt_fg: Color32,
    pub tag_tgt_bg: Color32,
    pub tag_warn_fg: Color32,
    pub tag_warn_bg: Color32,
    pub tag_err_fg: Color32,
    pub tag_err_bg: Color32,
}

impl StudioPalette {
    pub fn dark() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(15, 18, 24),
            bg_surface: Color32::from_rgb(22, 27, 35),
            bg_elevated: Color32::from_rgb(32, 39, 51),
            bg_popup: Color32::from_rgb(28, 34, 46),
            bg_input: Color32::from_rgb(13, 16, 22),
            bg_row_alt: Color32::from_rgb(20, 24, 32),
            // Subtle slate-indigo surface shift for active row focus so inline chips stay crisp
            bg_row_selected: Color32::from_rgb(30, 45, 71),
            bg_row_edited: Color32::from_rgba_unmultiplied(56, 189, 248, 14),
            bg_row_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            border_subtle: Color32::from_rgb(46, 55, 70),
            border_strong: Color32::from_rgb(82, 96, 120),
            text_primary: Color32::from_rgb(242, 246, 252),
            text_secondary: Color32::from_rgb(198, 208, 224),
            text_muted: Color32::from_rgb(150, 164, 188),
            text_on_selected: Color32::from_rgb(248, 250, 255),
            accent: Color32::from_rgb(96, 165, 250),
            accent_soft: Color32::from_rgba_unmultiplied(96, 165, 250, 38),
            // #2563EB with white text -> 5.07:1 WCAG AA contrast
            btn_primary_bg: Color32::from_rgb(37, 99, 235),
            btn_primary_fg: Color32::WHITE,
            ok: Color32::from_rgb(86, 211, 148),
            edited: Color32::from_rgb(96, 186, 255),
            warning: Color32::from_rgb(245, 194, 92),
            warning_bg: Color32::from_rgba_unmultiplied(245, 194, 92, 28),
            error: Color32::from_rgb(248, 122, 122),
            error_bg: Color32::from_rgba_unmultiplied(248, 122, 122, 32),
            // Source tag chips: cool steel-blue (9.5:1 contrast)
            tag_src_fg: Color32::from_rgb(203, 224, 255),
            tag_src_bg: Color32::from_rgb(31, 48, 71),
            // Target valid tag chips: crisp teal-cyan (9.3:1 contrast, distinct from Source)
            tag_tgt_fg: Color32::from_rgb(125, 242, 216),
            tag_tgt_bg: Color32::from_rgb(18, 58, 54),
            // Target altered/extra tag chips: high-contrast amber (8.4:1 contrast)
            tag_warn_fg: Color32::from_rgb(255, 213, 128),
            tag_warn_bg: Color32::from_rgb(74, 51, 16),
            // Invalid/corrupt tag chips: high-contrast crimson (7.8:1 contrast)
            tag_err_fg: Color32::from_rgb(255, 180, 180),
            tag_err_bg: Color32::from_rgb(82, 28, 34),
        }
    }
}

/// Loads crisp native OS fonts (`Segoe UI` for upright sans labels, `Consolas` for tabular monospace)
/// while keeping egui's built-in fonts as fallbacks for CJK and Unicode symbols.
fn install_crisp_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"));
        let fonts_dir = windir.join("Fonts");

        if let Ok(bytes) = std::fs::read(fonts_dir.join("segoeui.ttf")) {
            fonts
                .font_data
                .insert("segoe_ui".to_owned(), FontData::from_owned(bytes).into());
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                fam.insert(0, "segoe_ui".to_owned());
            }
        }

        let mono_candidates = ["consola.ttf", "CascadiaMono.ttf"];
        for file in mono_candidates {
            if let Ok(bytes) = std::fs::read(fonts_dir.join(file)) {
                fonts
                    .font_data
                    .insert("sys_mono".to_owned(), FontData::from_owned(bytes).into());
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                    fam.insert(0, "sys_mono".to_owned());
                }
                break;
            }
        }
    }

    ctx.set_fonts(fonts);
}

/// Applies crisp typography, 4px grid spacing, and dark studio styling to egui.
pub fn apply_studio_theme(ctx: &egui::Context) -> StudioPalette {
    install_crisp_fonts(ctx);
    let p = StudioPalette::dark();

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(SPACE_SM, SPACE_SM);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(SPACE_MD as i8);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.menu_spacing = SPACE_XS;
    style.spacing.indent = SPACE_LG;
    style.spacing.scroll.bar_width = 8.0;

    style.text_styles.insert(
        egui::TextStyle::Body,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        FontId::new(15.0, FontFamily::Proportional),
    );

    let mut v = egui::Visuals::dark();

    v.panel_fill = p.bg_canvas;
    v.window_fill = p.bg_popup;
    v.extreme_bg_color = p.bg_input;
    v.faint_bg_color = p.bg_row_alt;
    v.override_text_color = Some(p.text_primary);
    v.selection.bg_fill = p.bg_row_selected;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);

    let elevated_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(145),
    };
    v.popup_shadow = elevated_shadow;
    v.window_shadow = elevated_shadow;
    v.menu_corner_radius = CornerRadius::same(6);
    v.window_corner_radius = CornerRadius::same(6);
    v.window_stroke = Stroke::new(1.0_f32, p.border_strong);

    v.widgets.noninteractive.bg_fill = p.bg_surface;
    v.widgets.noninteractive.weak_bg_fill = p.bg_surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    v.widgets.inactive.bg_fill = p.bg_elevated;
    v.widgets.inactive.weak_bg_fill = p.bg_elevated;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.inactive.corner_radius = CornerRadius::same(4);

    v.widgets.hovered.bg_fill = Color32::from_rgb(42, 50, 64);
    v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.hovered.corner_radius = CornerRadius::same(4);

    v.widgets.active.bg_fill = p.accent_soft;
    v.widgets.active.weak_bg_fill = p.accent_soft;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.active.corner_radius = CornerRadius::same(4);

    style.visuals = v;
    ctx.set_style(style);
    p
}

fn chip_format_for_tag(
    token: &str,
    mode: TagRenderMode<'_>,
    seen_counts: &mut BTreeMap<String, usize>,
    source_counts: Option<&BTreeMap<String, usize>>,
    palette: &StudioPalette,
    font_size: f32,
) -> TextFormat {
    if token == "[END]" || token == DECODING_ERROR_PLACEHOLDER {
        return TextFormat {
            font_id: FontId::new(font_size, FontFamily::Monospace),
            color: palette.tag_err_fg,
            background: palette.tag_err_bg,
            ..Default::default()
        };
    }

    match mode {
        TagRenderMode::Source => TextFormat {
            font_id: FontId::new(font_size, FontFamily::Monospace),
            color: palette.tag_src_fg,
            background: palette.tag_src_bg,
            ..Default::default()
        },
        TagRenderMode::Target { .. } => {
            let occ = seen_counts.entry(token.to_string()).or_insert(0);
            *occ += 1;
            let allowed = source_counts.and_then(|m| m.get(token)).copied().unwrap_or(0);
            let (color, background) = if *occ <= allowed {
                (palette.tag_tgt_fg, palette.tag_tgt_bg)
            } else {
                // Tag was altered (not in Source) or appears more times than in Source
                (palette.tag_warn_fg, palette.tag_warn_bg)
            };
            TextFormat {
                font_id: FontId::new(font_size, FontFamily::Monospace),
                color,
                background,
                ..Default::default()
            }
        }
    }
}

/// Builds a crisp tabular-monospace `LayoutJob` for Inspector Source/Target dialogue boxes
/// with distinct high-contrast inline chips for Source vs Target (flagging altered/extra tags).
pub fn build_highlighted_dialog_job(
    text: &str,
    mode: TagRenderMode<'_>,
    palette: &StudioPalette,
    wrap_width: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let normal_fmt = TextFormat {
        font_id: FontId::new(13.0, FontFamily::Monospace),
        color: palette.text_primary,
        ..Default::default()
    };

    let source_counts = match mode {
        TagRenderMode::Source => None,
        TagRenderMode::Target { source } => Some(count_inline_tags(source)),
    };
    let mut seen_counts = BTreeMap::new();

    let spans = scan_inline_tags(text);
    let mut cursor = 0usize;
    for span in spans {
        if cursor < span.start {
            job.append(&text[cursor..span.start], 0.0, normal_fmt.clone());
        }
        let fmt = chip_format_for_tag(
            &span.token,
            mode,
            &mut seen_counts,
            source_counts.as_ref(),
            palette,
            12.0,
        );
        job.append(&text[span.start..span.end], 0.0, fmt);
        cursor = span.end;
    }
    if cursor < text.len() {
        job.append(&text[cursor..], 0.0, normal_fmt);
    }
    job
}

/// Builds a compact single-line tabular-monospace `LayoutJob` for translation table cells
/// with high-contrast inline tag chips (distinct Source vs Target, flagging altered/extra tags).
pub fn build_table_preview_job(
    text: &str,
    base_color: Color32,
    mode: TagRenderMode<'_>,
    palette: &StudioPalette,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal_fmt = TextFormat {
        font_id: FontId::new(12.5, FontFamily::Monospace),
        color: base_color,
        ..Default::default()
    };

    let source_counts = match mode {
        TagRenderMode::Source => None,
        TagRenderMode::Target { source } => Some(count_inline_tags(source)),
    };
    let mut seen_counts = BTreeMap::new();

    let clean = text.replace('\r', "").replace('\n', " / ");
    let spans = scan_inline_tags(&clean);
    let mut cursor = 0usize;
    for span in spans {
        if cursor < span.start {
            job.append(&clean[cursor..span.start], 0.0, normal_fmt.clone());
        }
        let fmt = chip_format_for_tag(
            &span.token,
            mode,
            &mut seen_counts,
            source_counts.as_ref(),
            palette,
            11.5,
        );
        job.append(&clean[span.start..span.end], 0.0, fmt);
        cursor = span.end;
    }
    if cursor < clean.len() {
        job.append(&clean[cursor..], 0.0, normal_fmt);
    }
    job
}
