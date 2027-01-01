use eframe::egui::{self, CornerRadius, RichText, Stroke};

use crate::gmd_core::LogLevel;
use crate::i18n::t;
use crate::state::{format_bytes, StudioState};
use crate::theme::{StudioPalette, STATUS_BAR_HEIGHT};

pub fn render_status_bar_and_log_drawer(
    ctx: &egui::Context,
    state: &mut StudioState,
    palette: &StudioPalette,
) {
    let lang = state.ui_lang;
    // Strict app/file telemetry status bar (3 clipped segments aligned to 4px grid, zero overflow)
    egui::TopBottomPanel::bottom("studio_status_bar")
        .exact_height(STATUS_BAR_HEIGHT)
        .show_separator_line(true)
        .frame(
            egui::Frame::NONE
                .fill(palette.bg_surface)
                .inner_margin(egui::Margin::symmetric(12, 4)),
        )
        .show(ctx, |ui| {
            let total_w = ui.available_width();
            let left_w = (total_w * 0.33).clamp(200.0, 340.0);
            let right_w = (total_w * 0.23).clamp(160.0, 240.0);
            let center_w = (total_w - left_w - right_w - 24.0).max(160.0);

            let has_rows = !state.rows.is_empty();
            let row_count = state.rows.len();
            let metrics = if has_rows {
                Some(state.row_metrics())
            } else {
                None
            };
            let is_dirty = state.active_is_dirty();
            let has_active = state.active_gmd.is_some();
            let mut toggle_logs = false;

            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;

                // LEFT SEGMENT: Binary file telemetry (Ptr, Text offset, Size)
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_size(egui::vec2(left_w, 20.0));
                        ui.set_clip_rect(ui.max_rect());
                        if let Some(h) = &state.active_header {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Ptr {}/{}  ·  Text 0x{:X}  ·  {}",
                                        h.valid_pointers,
                                        h.total_pointers,
                                        h.text_block_offset,
                                        format_bytes(h.file_size)
                                    ))
                                    .size(11.0)
                                    .monospace()
                                    .color(palette.text_secondary),
                                )
                                .truncate(),
                            );
                        } else {
                            ui.label(
                                RichText::new(t(lang, "No file loaded", "Belum ada file"))
                                    .size(11.0)
                                    .monospace()
                                    .color(palette.text_muted),
                            );
                        }
                    },
                );

                // CENTER SEGMENT: Entries, progress %, UTF-8 encoding, QA count & dynamic progress bar
                ui.allocate_ui_with_layout(
                    egui::vec2(center_w, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_size(egui::vec2(center_w, 20.0));
                        ui.set_clip_rect(ui.max_rect());
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if let Some(m) = metrics {
                            let pct = if m.translatable == 0 {
                                100
                            } else {
                                ((m.translated as f32 / m.translatable as f32) * 100.0).round()
                                    as u32
                            };
                            let entries_word = t(lang, "entries", "entri");
                            ui.label(
                                RichText::new(format!(
                                    "{row_count} {entries_word}  ·  {}/{} ({pct}%)  ·  UTF-8",
                                    m.translated, m.translatable
                                ))
                                .size(11.0)
                                .monospace()
                                .color(palette.text_secondary),
                            );
                            if m.warnings > 0 {
                                ui.label(
                                    RichText::new(format!("QA: {}", m.warnings))
                                        .size(11.0)
                                        .strong()
                                        .monospace()
                                        .color(palette.warning),
                                );
                            }
                        }

                        if state.is_busy {
                            if metrics.is_some() {
                                ui.separator();
                            }
                            let bar_w = ui.available_width().clamp(72.0, 170.0);
                            ui.add(
                                egui::ProgressBar::new(state.progress_fraction)
                                    .desired_width(bar_w)
                                    .desired_height(14.0)
                                    .animate(true)
                                    .text(RichText::new(&state.progress_label).small()),
                            )
                            .on_hover_text(&state.progress_label);
                        }
                    },
                );

                // RIGHT SEGMENT: Sync status & Log Drawer toggle
                ui.allocate_ui_with_layout(
                    egui::vec2(right_w, 20.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.set_min_size(egui::vec2(right_w, 20.0));
                        ui.set_clip_rect(ui.max_rect());
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let log_label = if state.unread_errors > 0 {
                            format!("Logs (!{} err)", state.unread_errors)
                        } else if state.unread_warnings > 0 {
                            format!("Logs ({} warn)", state.unread_warnings)
                        } else {
                            format!("Logs ({})", state.logs.len())
                        };
                        let log_color = if state.unread_errors > 0 {
                            palette.error
                        } else if state.unread_warnings > 0 {
                            palette.warning
                        } else if state.show_log_drawer {
                            palette.text_primary
                        } else {
                            palette.text_secondary
                        };

                        let btn = egui::Button::new(
                            RichText::new(log_label)
                                .size(11.0)
                                .monospace()
                                .color(log_color),
                        )
                        .fill(if state.show_log_drawer {
                            palette.bg_elevated
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(if state.show_log_drawer {
                            Stroke::new(1.0_f32, palette.accent)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(4));
                        if ui
                            .add(btn)
                            .on_hover_text(t(
                                lang,
                                "Toggle Log Drawer (Ctrl+L)",
                                "Buka/Tutup Panel Log (Ctrl+L)",
                            ))
                            .clicked()
                        {
                            toggle_logs = true;
                        }

                        if has_active {
                            ui.separator();
                            if is_dirty {
                                ui.label(
                                    RichText::new(t(lang, "Unsaved *", "Belum Disimpan *"))
                                        .size(11.0)
                                        .strong()
                                        .monospace()
                                        .color(palette.warning),
                                );
                            } else {
                                ui.label(
                                    RichText::new(t(lang, "Synced", "Tersimpan"))
                                        .size(11.0)
                                        .monospace()
                                        .color(palette.ok),
                                );
                            }
                        }
                    },
                );
            });

            if toggle_logs {
                state.toggle_log_drawer();
            }
        });

    // Collapsible Log Drawer (hidden by default)
    if state.show_log_drawer {
        egui::TopBottomPanel::bottom("studio_log_drawer")
            .resizable(true)
            .default_height(165.0)
            .min_height(100.0)
            .max_height(340.0)
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg_input)
                    .stroke(Stroke::new(1.0_f32, palette.border_subtle))
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("OUTPUT LOG")
                            .size(11.0)
                            .strong()
                            .monospace()
                            .color(palette.text_secondary),
                    );
                    ui.label(
                        RichText::new(&state.progress_label)
                            .small()
                            .color(palette.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("x").clicked() {
                            state.show_log_drawer = false;
                        }
                        if ui.small_button(t(lang, "Clear", "Bersihkan")).clicked() {
                            state.logs.clear();
                        }
                        if ui.small_button(t(lang, "Copy", "Salin")).clicked() {
                            ctx.copy_text(state.format_logs_dump());
                        }
                        ui.checkbox(
                            &mut state.auto_scroll_log,
                            RichText::new(t(lang, "Auto-scroll", "Gulir otomatis")).small(),
                        );
                    });
                });

                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("studio_log_scroll")
                    .stick_to_bottom(state.auto_scroll_log)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for entry in &state.logs {
                            let (tag, col) = match entry.level {
                                LogLevel::Info => ("INFO", palette.text_muted),
                                LogLevel::Success => ("OK  ", palette.ok),
                                LogLevel::Warning => ("WARN", palette.warning),
                                LogLevel::Error => ("ERR ", palette.error),
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("#{:03} [{tag}]", entry.seq))
                                        .small()
                                        .monospace()
                                        .color(col),
                                );
                                ui.label(
                                    RichText::new(&entry.message)
                                        .small()
                                        .monospace()
                                        .color(palette.text_primary),
                                );
                            });
                        }
                    });
            });
    }
}
