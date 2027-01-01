use std::path::PathBuf;

use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::i18n::t;
use crate::state::{StudioState, WorkspaceMode};
use crate::theme::{StudioPalette, SPACE_SM, SPACE_XS};

pub fn render_explorer_pane(ctx: &egui::Context, state: &mut StudioState, palette: &StudioPalette) {
    if !state.show_explorer {
        return;
    }
    let lang = state.ui_lang;

    egui::SidePanel::left("project_explorer")
        .resizable(true)
        .default_width(248.0)
        .min_width(196.0)
        .max_width(380.0)
        .show_separator_line(true)
        .frame(
            egui::Frame::NONE
                .fill(palette.bg_surface)
                .inner_margin(egui::Margin::ZERO),
        )
        .show(ctx, |ui| {
            // 1. Header: title + tabular count badge + vertically aligned Sync / Close
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 8,
                    top: 8,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    let mut close_clicked = false;
                    let mut sync_folder: Option<PathBuf> = None;
                    let folder_opt = state.project_folder.clone();
                    let is_busy = state.is_busy;
                    let file_count = state.project_files.len();

                    egui::Sides::new().spacing(6.0).height(24.0).show(
                        ui,
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new("PROJECT EXPLORER")
                                    .size(11.0)
                                    .strong()
                                    .color(palette.text_secondary),
                            );
                            if file_count > 0 {
                                egui::Frame::NONE
                                    .fill(palette.bg_elevated)
                                    .stroke(Stroke::new(1.0_f32, palette.border_subtle))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(file_count.to_string())
                                                .size(10.5)
                                                .monospace()
                                                .color(palette.text_muted),
                                        );
                                    });
                            }
                        },
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let close_btn = egui::Button::new(
                                RichText::new("x").small().color(palette.text_muted),
                            )
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(20.0, 20.0));
                            if ui
                                .add(close_btn)
                                .on_hover_text(t(
                                    lang,
                                    "Hide Explorer (Ctrl+\\)",
                                    "Sembunyikan Explorer (Ctrl+\\)",
                                ))
                                .clicked()
                            {
                                close_clicked = true;
                            }

                            if let Some(folder) = folder_opt {
                                if ui
                                    .add_enabled(
                                        !is_busy,
                                        egui::Button::new(RichText::new("Sync").small())
                                            .corner_radius(CornerRadius::same(4))
                                            .min_size(Vec2::new(0.0, 20.0)),
                                    )
                                    .on_hover_text(t(
                                        lang,
                                        "Refresh project folder file list",
                                        "Segarkan daftar file di folder proyek",
                                    ))
                                    .clicked()
                                {
                                    sync_folder = Some(folder);
                                }
                            }
                        },
                    );

                    if close_clicked {
                        state.show_explorer = false;
                    }
                    if let Some(folder) = sync_folder {
                        state.start_scan_project_folder(ctx.clone(), folder);
                    }
                });

            // 2. Filter input + recursive toggle (always accessible when a project folder is set!)
            if !state.project_files.is_empty() || state.project_folder.is_some() {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 12,
                        top: 0,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        if !state.project_files.is_empty() {
                            let filter_id = ui.make_persistent_id("explorer_filter_input");
                            let focused = ui.memory(|m| m.has_focus(filter_id));
                            egui::Frame::NONE
                                .fill(palette.bg_input)
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if focused {
                                        palette.accent
                                    } else {
                                        palette.border_subtle
                                    },
                                ))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        paint_search_icon(ui, palette.text_muted);

                                        let clear_w = if state.explorer_filter.is_empty() {
                                            0.0
                                        } else {
                                            20.0
                                        };
                                        let edit_w = (ui.available_width() - clear_w).max(60.0);
                                        ui.add_sized(
                                            Vec2::new(edit_w, 18.0),
                                            egui::TextEdit::singleline(&mut state.explorer_filter)
                                                .id(filter_id)
                                                .frame(false)
                                                .hint_text(t(
                                                    lang,
                                                    "Filter .gmd files...",
                                                    "Filter file .gmd...",
                                                )),
                                        );

                                        if !state.explorer_filter.is_empty() {
                                            let clr = egui::Button::new(
                                                RichText::new("x")
                                                    .small()
                                                    .color(palette.text_muted),
                                            )
                                            .fill(egui::Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE)
                                            .min_size(Vec2::new(16.0, 16.0));
                                            if ui.add(clr).clicked() {
                                                state.explorer_filter.clear();
                                            }
                                        }
                                    });
                                });
                        }

                        if state.project_folder.is_some() {
                            if !state.project_files.is_empty() {
                                ui.add_space(6.0);
                            }
                            if ui
                                .add_enabled(
                                    !state.is_busy,
                                    egui::Checkbox::new(
                                        &mut state.batch_recursive,
                                        RichText::new(t(
                                            lang,
                                            "Include subfolders",
                                            "Sertakan subfolder",
                                        ))
                                        .small()
                                        .color(palette.text_secondary),
                                    ),
                                )
                                .changed()
                            {
                                if let Some(folder) = state.project_folder.clone() {
                                    state.start_scan_project_folder(ctx.clone(), folder);
                                }
                            }
                        }
                    });
            }

            if state.project_files.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    let empty_msg = if state.project_folder.is_some() {
                        t(
                            lang,
                            "No .gmd files found here. Try enabling \"Include subfolders\".",
                            "Tidak ada file .gmd di folder ini. Coba aktifkan \"Sertakan subfolder\".",
                        )
                    } else {
                        t(lang, "No files loaded yet.", "Belum ada file dimuat.")
                    };
                    ui.label(
                        RichText::new(empty_msg)
                            .small()
                            .color(palette.text_muted),
                    );
                    ui.add_space(SPACE_SM);
                    if ui
                        .add_enabled(
                            !state.is_busy,
                            egui::Button::new(
                                RichText::new(t(
                                    lang,
                                    "Open Project Folder...",
                                    "Buka Folder Proyek...",
                                ))
                                .small(),
                            )
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(0.0, 28.0)),
                        )
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            state.workspace_mode = WorkspaceMode::Batch;
                            state.start_scan_project_folder(ctx.clone(), folder);
                        }
                    }
                });
                return;
            }

            // 3. Flat file list (reserve footer height cleanly so Batch Actions never clips)
            let has_batch_footer = state.project_files.len() > 1 || state.project_folder.is_some();
            let footer_h = if has_batch_footer { 72.0 } else { 0.0 };
            let list_h = (ui.available_height() - footer_h).max(36.0);

            let filter_q = state.explorer_filter.trim().to_lowercase();
            let mut clicked_path: Option<PathBuf> = None;
            let mut visible_count = 0usize;

            egui::ScrollArea::vertical()
                .id_salt("explorer_file_list")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;

                    for item in &state.project_files {
                        if !filter_q.is_empty()
                            && !item.display_name.to_lowercase().contains(&filter_q)
                        {
                            continue;
                        }
                        visible_count += 1;

                        let is_active = state.active_gmd.as_ref() == Some(&item.path);
                        let row_id = ui.id().with(&item.path);
                        let prev_hovered = ui
                            .ctx()
                            .memory(|m| m.data.get_temp::<bool>(row_id).unwrap_or(false));
                        let row_bg = if is_active {
                            palette.bg_row_selected
                        } else if prev_hovered {
                            palette.bg_row_hover
                        } else {
                            egui::Color32::TRANSPARENT
                        };

                        let row_frame = egui::Frame::NONE
                            .fill(row_bg)
                            .inner_margin(egui::Margin {
                                left: 12,
                                right: 12,
                                top: 8,
                                bottom: 8,
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());

                                // Row 1: Crisp 6px state dot + truncated filename + optional QA count
                                let dot_color = if item.dirty {
                                    palette.warning
                                } else if item.has_txt || item.translated_entries > 0 {
                                    palette.ok
                                } else {
                                    palette.text_muted
                                };

                                egui::Sides::new().spacing(6.0).show(
                                    ui,
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        paint_status_dot(ui, dot_color);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&item.display_name)
                                                    .size(12.5)
                                                    .color(if is_active {
                                                        palette.text_primary
                                                    } else {
                                                        palette.text_secondary
                                                    }),
                                            )
                                            .truncate(),
                                        );
                                    },
                                    |ui| {
                                        if item.warning_count > 0 {
                                            ui.label(
                                                RichText::new(format!("!{}", item.warning_count))
                                                    .size(10.5)
                                                    .strong()
                                                    .monospace()
                                                    .color(palette.warning),
                                            );
                                        }
                                    },
                                );

                                ui.add_space(SPACE_XS + 1.0);

                                // Row 2: Thin 2px progress bar + right-aligned tabular percentage
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0);
                                    let ratio = item.progress_ratio();
                                    let pct_w = 34.0;
                                    let bar_w = (ui.available_width() - pct_w - 6.0).max(36.0);
                                    let (bar_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(bar_w, 2.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        bar_rect,
                                        CornerRadius::same(1),
                                        palette.border_subtle,
                                    );
                                    if ratio > 0.0 {
                                        let fill_rect = egui::Rect::from_min_size(
                                            bar_rect.min,
                                            Vec2::new(bar_rect.width() * ratio, bar_rect.height()),
                                        );
                                        ui.painter().rect_filled(
                                            fill_rect,
                                            CornerRadius::same(1),
                                            if ratio >= 0.999 {
                                                palette.ok
                                            } else {
                                                palette.accent
                                            },
                                        );
                                    }

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:>3}%",
                                                    item.progress_percent()
                                                ))
                                                .size(11.0)
                                                .monospace()
                                                .color(if is_active {
                                                    palette.text_secondary
                                                } else {
                                                    palette.text_muted
                                                }),
                                            );
                                        },
                                    );
                                });
                            });

                        // Flat 3px left accent indicator for active file
                        if is_active {
                            let r = row_frame.response.rect;
                            let bar = egui::Rect::from_min_size(
                                egui::pos2(r.min.x, r.min.y),
                                Vec2::new(3.0, r.height()),
                            );
                            ui.painter().rect_filled(bar, 0.0, palette.accent);
                        }

                        // Single unified hover tooltip (no stacked inner tooltips)
                        let untranslated =
                            item.total_entries.saturating_sub(item.translated_entries);
                        let status_tip = if item.dirty {
                            t(lang, "Unsaved changes", "Perubahan belum disimpan")
                        } else if item.has_txt || item.translated_entries > 0 {
                            t(lang, "Synced", "Tersimpan")
                        } else {
                            t(lang, "Not translated yet", "Belum diterjemahkan")
                        };
                        let card_tooltip = format!(
                            "{}\nStatus: {status_tip}\nProgress: {}% ({}/{} · {} pending){}",
                            item.path.display(),
                            item.progress_percent(),
                            item.translated_entries,
                            item.total_entries,
                            untranslated,
                            if item.warning_count > 0 {
                                format!("\nQA warnings/errors: {}", item.warning_count)
                            } else {
                                String::new()
                            }
                        );

                        let resp = ui
                            .interact(row_frame.response.rect, row_id, egui::Sense::click())
                            .on_hover_text(card_tooltip);
                        ui.ctx()
                            .memory_mut(|m| m.data.insert_temp(row_id, resp.hovered()));
                        if resp.clicked() && !state.is_busy {
                            clicked_path = Some(item.path.clone());
                        }
                    }

                    // Subtle empty / single-file state
                    if visible_count == 0 {
                        ui.add_space(16.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(t(
                                    lang,
                                    "No matching .gmd files",
                                    "Tidak ada file .gmd yang cocok",
                                ))
                                .small()
                                .color(palette.text_muted),
                            );
                        });
                    } else if state.project_files.len() == 1 && filter_q.is_empty() {
                        ui.add_space(16.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(t(
                                    lang,
                                    "No other .gmd files",
                                    "Tidak ada file .gmd lain",
                                ))
                                .size(11.0)
                                .color(palette.text_muted),
                            );
                        });
                    }
                });

            if let Some(path) = clicked_path {
                state.request_open_gmd(ctx.clone(), path, false);
            }

            // 4. Compact Batch Actions Footer with crisp 1px top border
            if has_batch_footer {
                let top_y = ui.cursor().min.y;
                let row_x = ui.max_rect().x_range();
                ui.painter().line_segment(
                    [egui::pos2(row_x.min, top_y), egui::pos2(row_x.max, top_y)],
                    Stroke::new(1.0_f32, palette.border_subtle),
                );
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("BATCH ACTIONS")
                                .size(10.5)
                                .strong()
                                .monospace()
                                .color(palette.text_muted),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let half = ((ui.available_width() - SPACE_SM) * 0.5).max(70.0);
                            if ui
                                .add_enabled(
                                    !state.is_busy,
                                    egui::Button::new(
                                        RichText::new(t(lang, "Extract All", "Ekstrak Semua"))
                                            .small(),
                                    )
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(half, 28.0)),
                                )
                                .clicked()
                            {
                                state.start_batch_extract(ctx.clone());
                            }
                            let txt_ready = state.project_files.iter().filter(|f| f.has_txt).count();
                            if ui
                                .add_enabled(
                                    !state.is_busy && txt_ready > 0,
                                    egui::Button::new(
                                        RichText::new(format!("Rebuild ({txt_ready})")).small(),
                                    )
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(half, 28.0)),
                                )
                                .on_hover_text(t(
                                    lang,
                                    "Rebuild all .gmd files that have a companion .txt",
                                    "Rebuild semua file .gmd yang memiliki pasangan .txt",
                                ))
                                .clicked()
                            {
                                state.request_batch_rebuild(ctx.clone());
                            }
                        });
                    });
            }
        });
}

fn paint_status_dot(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(6.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, color);
}

fn paint_search_icon(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 14.0), egui::Sense::hover());
    let center = egui::pos2(rect.min.x + 5.2, rect.center().y - 0.8);
    let r = 3.8_f32;
    let stroke = Stroke::new(1.25_f32, color);
    ui.painter().circle_stroke(center, r, stroke);
    ui.painter().line_segment(
        [
            egui::pos2(center.x + 2.8, center.y + 2.8),
            egui::pos2(center.x + 6.0, center.y + 6.0),
        ],
        stroke,
    );
}
