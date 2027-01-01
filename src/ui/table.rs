use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

use crate::i18n::t;
use crate::qa::QaSeverity;
use crate::state::{RowFilter, StudioState, WorkspaceMode};
use crate::theme::{
    build_table_preview_job, StudioPalette, TagRenderMode, SPACE_SM, TABLE_ROW_HEIGHT,
};

const FILTER_CONTROL_HEIGHT: f32 = 28.0;

pub fn render_translation_table(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut StudioState,
    palette: &StudioPalette,
) {
    if state.rows.is_empty() {
        render_empty_workspace(ui, ctx, state, palette);
        return;
    }

    let lang = state.ui_lang;
    let total = state.rows.len();
    let metrics = state.row_metrics();
    let untranslated = metrics.untranslated;
    let edited = metrics.edited;
    let warnings = metrics.warnings;

    // Responsive Filter & Navigation Bar (single-row on wide screens, clean 2-row wrap below 620px)
    let filter_bar = egui::Frame::NONE
        .fill(palette.bg_surface)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let bar_w = ui.available_width();
            ui.set_width(bar_w);
            let compact = bar_w < 820.0;
            let stacked = bar_w < 600.0;
            let mut jump_next_untranslated = false;

            if stacked {
                // Row 1: Search input + Next Untranslated button (zero overlap at 960px min window)
                egui::Sides::new()
                    .spacing(8.0)
                    .height(FILTER_CONTROL_HEIGHT)
                    .show(
                        ui,
                        |ui| {
                            let search_w = (bar_w - 132.0).clamp(120.0, 260.0);
                            render_search_input(ui, state, palette, search_w, true);
                        },
                        |ui| {
                            if render_next_untranslated_btn(ui, lang, palette, true) {
                                jump_next_untranslated = true;
                            }
                        },
                    );
                ui.add_space(6.0);
                // Row 2: Grouped filter pills
                render_filter_pill_group(
                    ui,
                    state,
                    palette,
                    true,
                    total,
                    untranslated,
                    edited,
                    warnings,
                );
            } else {
                let search_w = if compact {
                    (bar_w * 0.22).clamp(120.0, 170.0)
                } else {
                    (bar_w * 0.26).clamp(160.0, 240.0)
                };
                egui::Sides::new()
                    .spacing(8.0)
                    .height(FILTER_CONTROL_HEIGHT)
                    .show(
                        ui,
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            render_search_input(ui, state, palette, search_w, compact);
                            render_filter_pill_group(
                                ui,
                                state,
                                palette,
                                compact,
                                total,
                                untranslated,
                                edited,
                                warnings,
                            );
                        },
                        |ui| {
                            if render_next_untranslated_btn(ui, lang, palette, compact) {
                                jump_next_untranslated = true;
                            }
                        },
                    );
            }

            if jump_next_untranslated {
                let cur = state.selected_row;
                state.jump_next_untranslated(cur);
                state.focus_target_editor = true;
            }
        });

    // Crisp 1px bottom hairline beneath filter bar
    let fb_rect = filter_bar.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(fb_rect.min.x, fb_rect.max.y),
            egui::pos2(fb_rect.max.x, fb_rect.max.y),
        ],
        Stroke::new(1.0_f32, palette.border_subtle),
    );

    state.ensure_row_cache();
    if state.cached_filtered().is_empty() {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(t(
                        lang,
                        "No rows match the current filter or search query.",
                        "Tidak ada baris yang cocok dengan filter atau pencarian saat ini.",
                    ))
                    .color(palette.text_secondary),
                );
                ui.add_space(SPACE_SM);
                if ui
                    .button(t(
                        lang,
                        "Reset Filter & Search",
                        "Reset Filter & Pencarian",
                    ))
                    .clicked()
                {
                    state.search_query.clear();
                    state.row_filter = RowFilter::All;
                }
            });
        });
        return;
    }

    let scroll_target_pos = if state.scroll_to_selected {
        state.scroll_to_selected = false;
        state
            .selected_row
            .and_then(|sel| state.cached_filtered().iter().position(|&idx| idx == sel))
    } else {
        None
    };

    let filtered_len = state.cached_filtered().len();
    let header_h = 32.0_f32;

    let mut newly_selected: Option<usize> = None;
    let mut focus_editor = false;

    egui::Frame::NONE
        .fill(palette.bg_canvas)
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            let inner_avail = ui.available_size();
            let body_h = (inner_avail.y - header_h - 4.0).max(48.0);
            let table_x_bounds = ui.available_rect_before_wrap().x_range();
            let tight = inner_avail.x < 420.0;
            let idx_w = if tight { 52.0_f32 } else { 62.0_f32 };
            let ptr_w = if tight { 42.0_f32 } else { 52.0_f32 };
            let qa_w = if tight { 64.0_f32 } else { 74.0_f32 };

            ui.set_width(inner_avail.x);
            ui.push_id("studio_translation_table_responsive", |ui| {
                let mut builder = TableBuilder::new(ui)
                    .striped(true)
                    .resizable(false)
                    .auto_shrink([false, false])
                    .sense(egui::Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(idx_w)) // Index + 3-state left accent bar
                    .column(Column::exact(ptr_w)) // Pointer slot (monospace)
                    .column(Column::remainder().at_least(56.0).clip(true)) // Source (50%)
                    .column(Column::remainder().at_least(56.0).clip(true)) // Target (50%)
                    .column(Column::exact(qa_w)) // Compact QA badge
                    .min_scrolled_height(body_h)
                    .max_scroll_height(body_h);

                if let Some(row_pos) = scroll_target_pos {
                    builder = builder.scroll_to_row(row_pos, Some(egui::Align::Center));
                }

                builder
                    .header(header_h, |mut header| {
                        header.col(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("IDX")
                                    .size(11.0)
                                    .strong()
                                    .monospace()
                                    .color(palette.text_muted),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new("PTR")
                                    .size(11.0)
                                    .strong()
                                    .monospace()
                                    .color(palette.text_muted),
                            );
                        });
                        header.col(|ui| {
                            let src_label = if state.source_from_bak {
                                "SOURCE (.bak)"
                            } else {
                                "SOURCE"
                            };
                            ui.label(
                                RichText::new(src_label)
                                    .size(11.5)
                                    .strong()
                                    .color(palette.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new("TARGET")
                                    .size(11.5)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new("QA")
                                    .size(11.0)
                                    .strong()
                                    .monospace()
                                    .color(palette.text_muted),
                            );
                        });
                    })
                    .body(|body| {
                        body.rows(TABLE_ROW_HEIGHT, filtered_len, |mut row_ui| {
                            let visual_row = row_ui.index();
                            let entry_idx = state.cached_filtered()[visual_row];
                            let entry = &state.rows[entry_idx];
                            let is_selected = state.selected_row == Some(entry_idx);
                            let is_dirty = entry.is_dirty();
                            let is_edited = entry.is_edited();
                            let qa_sev = entry.max_qa_severity();

                            // Keep egui's default full-blue fill off; paint our own subtle surface shift + 3px left bar
                            row_ui.set_selected(false);

                            let row_tint = if is_selected {
                                Some(palette.bg_row_selected)
                            } else if qa_sev == Some(QaSeverity::Error) {
                                Some(palette.error_bg)
                            } else if qa_sev == Some(QaSeverity::Warning) {
                                Some(palette.warning_bg)
                            } else if is_dirty {
                                Some(palette.bg_row_edited)
                            } else {
                                None
                            };
                            let mut row_bg_slot: Option<(
                                egui::Painter,
                                egui::layers::ShapeIdx,
                                egui::Color32,
                            )> = None;

                            // Column 0: Index + clean 3px left accent indicator
                            let is_saved_translated =
                                !is_dirty && entry.is_translated() && !entry.is_empty_source();
                            row_ui.col(|ui| {
                                if let Some(bg) = row_tint {
                                    let full_clip = egui::Rect::from_x_y_ranges(
                                        table_x_bounds,
                                        ui.clip_rect().y_range(),
                                    );
                                    let bg_painter = ui.painter().with_clip_rect(full_clip);
                                    let shape_idx = bg_painter.add(egui::Shape::Noop);
                                    row_bg_slot = Some((bg_painter, shape_idx, bg));
                                }

                                if is_selected {
                                    let bar = egui::Rect::from_min_size(
                                        egui::pos2(ui.max_rect().min.x, ui.max_rect().min.y + 2.0),
                                        Vec2::new(3.0, TABLE_ROW_HEIGHT - 4.0),
                                    );
                                    ui.painter().rect_filled(bar, 1.5, palette.accent);
                                } else if is_dirty {
                                    let bar = egui::Rect::from_min_size(
                                        egui::pos2(ui.max_rect().min.x, ui.max_rect().min.y + 6.0),
                                        Vec2::new(3.0, TABLE_ROW_HEIGHT - 12.0),
                                    );
                                    ui.painter().rect_filled(bar, 1.5, palette.edited);
                                } else if is_saved_translated {
                                    let bar = egui::Rect::from_min_size(
                                        egui::pos2(ui.max_rect().min.x, ui.max_rect().min.y + 8.0),
                                        Vec2::new(2.0, TABLE_ROW_HEIGHT - 16.0),
                                    );
                                    ui.painter().rect_filled(bar, 1.0, palette.ok);
                                }

                                ui.add_space(8.0);
                                let idx_color = if is_selected {
                                    palette.text_on_selected
                                } else if is_dirty {
                                    palette.edited
                                } else if is_saved_translated {
                                    palette.ok
                                } else {
                                    palette.text_muted
                                };
                                let mut idx_rt = RichText::new(format!("{:03}", entry.index))
                                    .size(12.0)
                                    .monospace()
                                    .color(idx_color);
                                if is_selected || is_dirty {
                                    idx_rt = idx_rt.strong();
                                }
                                ui.label(idx_rt);

                                if is_dirty {
                                    ui.label(
                                        RichText::new("*")
                                            .small()
                                            .strong()
                                            .monospace()
                                            .color(if is_selected {
                                                palette.accent
                                            } else {
                                                palette.edited
                                            }),
                                    )
                                    .on_hover_text(t(
                                        lang,
                                        "Edited row (not yet saved to .gmd)",
                                        "Baris diedit (belum disimpan ke .gmd)",
                                    ));
                                }
                            });

                            // Column 1: Pointer slot (tabular monospace)
                            row_ui.col(|ui| {
                                ui.label(
                                    RichText::new(format!("{:03}", entry.pointer_index))
                                        .size(12.0)
                                        .monospace()
                                        .color(if is_selected {
                                            palette.text_secondary
                                        } else {
                                            palette.text_muted
                                        }),
                                );
                            });

                            // Column 2: Source (Locked reference — distinct Source inline tag chips)
                            row_ui.col(|ui| {
                                let src_color = if is_selected {
                                    palette.text_secondary
                                } else {
                                    palette.text_muted
                                };
                                let job = build_table_preview_job(
                                    &entry.source,
                                    src_color,
                                    TagRenderMode::Source,
                                    palette,
                                );
                                let lbl = ui.add(egui::Label::new(job).truncate());
                                if entry.source.len() > 50 || entry.source.contains('[') {
                                    lbl.on_hover_text(&entry.source);
                                }
                            });

                            // Column 3: Target (Editable primary — distinct Target chips + altered/extra highlight)
                            row_ui.col(|ui| {
                                if entry.target.is_empty() {
                                    ui.label(
                                        RichText::new(t(lang, "<empty>", "<kosong>"))
                                            .size(12.0)
                                            .monospace()
                                            .color(palette.text_muted),
                                    );
                                } else {
                                    let text_color = if is_selected {
                                        palette.text_on_selected
                                    } else if entry.is_translated() || is_edited {
                                        palette.text_primary
                                    } else {
                                        palette.text_secondary
                                    };
                                    let job = build_table_preview_job(
                                        &entry.target,
                                        text_color,
                                        TagRenderMode::Target {
                                            source: &entry.source,
                                        },
                                        palette,
                                    );
                                    let lbl = ui.add(egui::Label::new(job).truncate());
                                    if entry.target.len() > 50 || entry.target.contains('[') {
                                        lbl.on_hover_text(&entry.target);
                                    }
                                }
                            });

                            // Column 4: Compact QA badge ONLY on warning/error
                            row_ui.col(|ui| {
                                let y_range = ui.max_rect().y_range();
                                let row_hovered = ui.ctx().pointer_hover_pos().is_some_and(|pos| {
                                    table_x_bounds.contains(pos.x) && y_range.contains(pos.y)
                                });

                                if let Some(sev) = qa_sev {
                                    let (fg, bg) = match sev {
                                        QaSeverity::Error => (palette.error, palette.error_bg),
                                        QaSeverity::Warning => (palette.warning, palette.warning_bg),
                                    };
                                    let first_code = entry
                                        .issues
                                        .first()
                                        .map(|i| i.code)
                                        .unwrap_or("QA");
                                    let badge_label = if entry.issues.len() > 1 {
                                        format!("{first_code}+{}", entry.issues.len() - 1)
                                    } else {
                                        first_code.to_string()
                                    };
                                    let tooltip = entry
                                        .issues
                                        .iter()
                                        .map(|i| format!("- [{}] {}", i.code, i.message))
                                        .collect::<Vec<_>>()
                                        .join("\n");

                                    let pill = egui::Frame::NONE
                                        .fill(bg)
                                        .stroke(Stroke::new(1.0_f32, fg))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(badge_label)
                                                    .size(10.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(fg),
                                            );
                                        });
                                    pill.response.on_hover_text(tooltip);
                                } else if row_hovered {
                                    let (cue, col, tip) = if is_dirty {
                                        (
                                            "MOD",
                                            palette.edited,
                                            t(
                                                lang,
                                                "Edited row (unsaved)",
                                                "Baris telah diedit (belum disimpan)",
                                            ),
                                        )
                                    } else if entry.is_translated() {
                                        (
                                            "OK",
                                            palette.ok,
                                            t(
                                                lang,
                                                "Saved translation",
                                                "Terjemahan tersimpan",
                                            ),
                                        )
                                    } else {
                                        (
                                            "Edit",
                                            palette.text_muted,
                                            t(
                                                lang,
                                                "Click to edit in Inspector",
                                                "Klik untuk mengedit di Inspector",
                                            ),
                                        )
                                    };
                                    ui.label(RichText::new(cue).small().monospace().color(col))
                                        .on_hover_text(tip);
                                }
                            });

                            let r = row_ui.response();
                            if let Some((bg_painter, shape_idx, bg)) = row_bg_slot {
                                bg_painter.set(shape_idx, egui::Shape::rect_filled(r.rect, 0.0, bg));
                            }
                            if r.clicked() {
                                newly_selected = Some(entry_idx);
                            }
                            if r.double_clicked() {
                                newly_selected = Some(entry_idx);
                                focus_editor = true;
                            }
                        });
                    });
            });
        });

    if let Some(idx) = newly_selected {
        state.selected_row = Some(idx);
        if focus_editor {
            state.show_inspector = true;
            state.focus_target_editor = true;
        }
    }
}

fn render_search_input(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    palette: &StudioPalette,
    search_w: f32,
    compact: bool,
) {
    let lang = state.ui_lang;
    let hint = if compact {
        t(lang, "Search... (Ctrl+F)", "Cari... (Ctrl+F)")
    } else {
        t(
            lang,
            "Search source / target / index... (Ctrl+F)",
            "Cari source / target / index... (Ctrl+F)",
        )
    };
    let search_resp = ui.add_sized(
        Vec2::new(search_w, FILTER_CONTROL_HEIGHT),
        egui::TextEdit::singleline(&mut state.search_query)
            .hint_text(hint)
            .vertical_align(egui::Align::Center),
    );
    if state.focus_search_box {
        search_resp.request_focus();
        state.focus_search_box = false;
    }
    if !state.search_query.is_empty()
        && ui
            .add(
                egui::Button::new(RichText::new("x").small().color(palette.text_secondary))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(24.0, FILTER_CONTROL_HEIGHT)),
            )
            .on_hover_text(t(lang, "Clear search", "Bersihkan pencarian"))
            .clicked()
    {
        state.search_query.clear();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_filter_pill_group(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    palette: &StudioPalette,
    compact: bool,
    total: usize,
    untranslated: usize,
    edited: usize,
    warnings: usize,
) {
    let lang = state.ui_lang;
    // Recessed segmented group container gives filter pills clear visual weight & alignment
    egui::Frame::NONE
        .fill(palette.bg_canvas)
        .stroke(Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().button_padding = egui::vec2(8.0, 2.0);

                let all_lbl = format!("{} ({total})", t(lang, "All", "Semua"));
                let untr_lbl = if compact {
                    format!("{} ({untranslated})", t(lang, "Untr", "Belum"))
                } else {
                    format!("{} ({untranslated})", t(lang, "Untranslated", "Belum"))
                };
                let edit_lbl = if compact {
                    format!("{} ({edited})", t(lang, "Edit", "Edit"))
                } else {
                    format!("{} ({edited})", t(lang, "Edited", "Diedit"))
                };
                let warn_lbl = if compact {
                    format!("QA ({warnings})")
                } else {
                    format!("{} ({warnings})", t(lang, "Warning", "Peringatan"))
                };

                filter_segment_pill(
                    ui,
                    &mut state.row_filter,
                    RowFilter::All,
                    &all_lbl,
                    "Ctrl+1",
                    false,
                    palette,
                );
                filter_segment_pill(
                    ui,
                    &mut state.row_filter,
                    RowFilter::Untranslated,
                    &untr_lbl,
                    "Ctrl+2",
                    false,
                    palette,
                );
                filter_segment_pill(
                    ui,
                    &mut state.row_filter,
                    RowFilter::Edited,
                    &edit_lbl,
                    "Ctrl+3",
                    false,
                    palette,
                );
                filter_segment_pill(
                    ui,
                    &mut state.row_filter,
                    RowFilter::Warning,
                    &warn_lbl,
                    "Ctrl+4",
                    warnings > 0,
                    palette,
                );
            });
        });
}

fn filter_segment_pill(
    ui: &mut egui::Ui,
    current: &mut RowFilter,
    target: RowFilter,
    label: &str,
    shortcut: &str,
    emphasize_warning: bool,
    palette: &StudioPalette,
) {
    let selected = *current == target;
    let text_color = if selected {
        if emphasize_warning {
            palette.warning
        } else {
            palette.text_primary
        }
    } else if emphasize_warning {
        palette.warning
    } else {
        palette.text_muted
    };
    let fill = if selected {
        if emphasize_warning {
            palette.warning_bg
        } else {
            palette.bg_elevated
        }
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(
            1.0_f32,
            if emphasize_warning {
                palette.warning
            } else {
                palette.accent
            },
        )
    } else {
        Stroke::NONE
    };

    let mut rt = RichText::new(label).size(11.5).monospace().color(text_color);
    if selected {
        rt = rt.strong();
    }

    let btn = egui::Button::new(rt)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(3))
        .min_size(Vec2::new(0.0, FILTER_CONTROL_HEIGHT - 4.0));

    if ui
        .add(btn)
        .on_hover_text(format!("Filter {label} ({shortcut})"))
        .clicked()
    {
        *current = target;
    }
}

fn render_next_untranslated_btn(
    ui: &mut egui::Ui,
    lang: crate::i18n::UiLang,
    palette: &StudioPalette,
    compact: bool,
) -> bool {
    let next_lbl = if compact {
        t(lang, "Next Untr >", "Lanjut >")
    } else {
        t(lang, "Next Untranslated >", "Belum Diterjemahkan >")
    };
    let next_btn = egui::Button::new(RichText::new(next_lbl).small().color(palette.text_primary))
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(0.0, FILTER_CONTROL_HEIGHT));
    ui.add(next_btn)
        .on_hover_text(t(
            lang,
            "Jump to the next untranslated row",
            "Lompat ke baris belum diterjemahkan berikutnya",
        ))
        .clicked()
}

fn render_empty_workspace(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut StudioState,
    palette: &StudioPalette,
) {
    let lang = state.ui_lang;
    let avail = ui.available_size();
    let card_w = (avail.x - 32.0).clamp(280.0, 440.0);
    let top_pad = ((avail.y - 168.0) * 0.42).max(24.0);

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);
        egui::Frame::NONE
            .fill(palette.bg_surface)
            .stroke(Stroke::new(1.0_f32, palette.border_subtle))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(24))
            .show(ui, |ui| {
                ui.set_width((card_w - 48.0).max(232.0));
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("RE6 Localization Tool")
                            .size(17.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(t(
                            lang,
                            "No .gmd file is currently open. Open a .gmd file to translate side-by-side, or open a project folder for batch mode.",
                            "Belum ada file .gmd terbuka. Buka file .gmd untuk menerjemahkan side-by-side, atau buka folder proyek untuk mode batch.",
                        ))
                        .color(palette.text_secondary),
                    );
                    ui.add_space(16.0);
                    let btn_gap = 12.0;
                    let btn_w = ((ui.available_width() - btn_gap) * 0.5).max(110.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = btn_gap;
                        let open_file_btn = egui::Button::new(
                            RichText::new(t(lang, "Open .GMD File", "Buka File .GMD"))
                                .strong()
                                .color(palette.btn_primary_fg),
                        )
                        .fill(palette.btn_primary_bg)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(btn_w, 32.0));
                        if ui.add_enabled(!state.is_busy, open_file_btn).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("RE6 GMD File", &["gmd"])
                                .pick_file()
                            {
                                state.workspace_mode = WorkspaceMode::Single;
                                state.start_load_gmd(ctx.clone(), path);
                            }
                        }

                        if ui
                            .add_enabled(
                                !state.is_busy,
                                egui::Button::new(t(
                                    lang,
                                    "Open Project Folder",
                                    "Buka Folder Proyek",
                                ))
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(btn_w, 32.0)),
                            )
                            .clicked()
                        {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                state.workspace_mode = WorkspaceMode::Batch;
                                state.start_scan_project_folder(ctx.clone(), folder);
                            }
                        }
                    });
                });
            });
    });
}
