use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::i18n::t;
use crate::qa::{compare_inline_tags, QaSeverity};
use crate::state::StudioState;
use crate::theme::{
    build_highlighted_dialog_job, StudioPalette, TagRenderMode, SPACE_MD, SPACE_SM, SPACE_XS,
};

pub fn render_inspector_pane(
    ctx: &egui::Context,
    state: &mut StudioState,
    palette: &StudioPalette,
) {
    if !state.show_inspector {
        return;
    }

    let frame = egui::Frame::NONE
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.0_f32, palette.border_subtle))
        .inner_margin(egui::Margin::same(12));

    egui::SidePanel::right("studio_inspector_right")
        .resizable(true)
        .default_width(340.0)
        .min_width(280.0)
        .max_width(560.0)
        .frame(frame)
        .show(ctx, |ui| {
            render_inspector_body(ui, state, palette);
        });
}

fn render_inspector_body(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    palette: &StudioPalette,
) {
    let lang = state.ui_lang;

    // Row 1 Header: title and close toggle
    let mut show_inspector = state.show_inspector;
    egui::Sides::new().spacing(8.0).show(
        ui,
        |ui| {
            ui.label(
                RichText::new(t(lang, "INSPECTOR & EDITOR", "INSPEKTOR & EDITOR"))
                    .size(11.0)
                    .strong()
                    .color(palette.text_secondary),
            );
        },
        |ui| {
            let close_btn = egui::Button::new(RichText::new("x").small().color(palette.text_muted))
                .fill(egui::Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .min_size(Vec2::new(20.0, 20.0));
            if ui
                .add(close_btn)
                .on_hover_text(t(lang, "Hide Inspector", "Sembunyikan Inspector"))
                .clicked()
            {
                show_inspector = false;
            }
        },
    );
    state.show_inspector = show_inspector;

    // Row 2: Active segment metadata strip (tabular monospace #IDX | Ptr | Rel | Abs + status badge)
    if let Some(idx) = state.selected_row.filter(|&i| i < state.rows.len()) {
        let row = &state.rows[idx];
        ui.add_space(SPACE_XS);
        egui::Sides::new().spacing(8.0).show(
            ui,
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "#{:03} · Ptr {:03} · Rel 0x{:06X} · Abs 0x{:X}",
                            row.index, row.pointer_index, row.relative_offset, row.absolute_offset
                        ))
                        .size(11.5)
                        .monospace()
                        .color(palette.text_muted),
                    )
                    .truncate(),
                );
            },
            |ui| {
                if row.is_dirty() {
                    egui::Frame::NONE
                        .fill(palette.bg_row_edited)
                        .stroke(Stroke::new(1.0_f32, palette.edited))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(t(lang, "MODIFIED", "DIEDIT"))
                                    .size(10.5)
                                    .strong()
                                    .monospace()
                                    .color(palette.edited),
                            );
                        });
                }
            },
        );
    }

    ui.add_space(SPACE_SM);
    ui.separator();
    ui.add_space(SPACE_SM);

    let Some(idx) = state.selected_row.filter(|&i| i < state.rows.len()) else {
        state.insert_br_trigger = false;
        state.insert_tag_token = None;
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new(t(
                    lang,
                    "Select a row in the table to start translating.",
                    "Pilih baris di tabel tengah untuk menerjemahkan.",
                ))
                .color(palette.text_muted),
            );
        });
        return;
    };

    egui::ScrollArea::vertical()
        .id_salt("inspector_right_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_source_and_editor(ui, state, idx, palette);
            ui.add_space(SPACE_MD);
            render_inline_qa(ui, state, idx, palette);
        });
}

fn render_source_and_editor(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    idx: usize,
    palette: &StudioPalette,
) {
    let lang = state.ui_lang;
    let source_text = state.rows[idx].source.clone();
    let is_busy = state.is_busy;

    let (src_chars, src_lines) = dialogue_stats(&source_text);

    // 1. SOURCE (LOCKED) header with character/line counter + Copy button
    egui::Sides::new().spacing(8.0).show(
        ui,
        |ui| {
            ui.label(
                RichText::new(t(lang, "SOURCE (LOCKED)", "SOURCE (TERKUNCI)"))
                    .size(11.0)
                    .strong()
                    .color(palette.text_secondary),
            );
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui
                .add_enabled(
                    !is_busy,
                    egui::Button::new(RichText::new(t(lang, "Copy", "Salin")).small())
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(0.0, 22.0)),
                )
                .on_hover_text(t(
                    lang,
                    "Copy Source text to Target",
                    "Salin teks Source ke Target",
                ))
                .clicked()
            {
                state.rows[idx].target = source_text.clone();
                state.recompute_row_qa(idx);
            }
            ui.label(
                RichText::new(format!("{src_chars} ch · {src_lines} ln"))
                    .size(11.0)
                    .monospace()
                    .color(palette.text_muted),
            )
            .on_hover_text(t(
                lang,
                "Source visible characters (excluding [BR]) and dialogue lines",
                "Jumlah karakter Source (tanpa [BR]) dan jumlah baris dialog",
            ));
        },
    );

    ui.add_space(SPACE_XS);

    egui::Frame::NONE
        .fill(palette.bg_input)
        .stroke(Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("source_locked_scroll", idx))
                .max_height(116.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let wrap_w = ui.available_width().max(120.0);
                    if source_text.is_empty() {
                        ui.label(
                            RichText::new(t(lang, "<empty entry>", "<entri kosong>"))
                                .size(12.5)
                                .monospace()
                                .color(palette.text_muted),
                        );
                    } else {
                        let job = build_highlighted_dialog_job(
                            &source_text,
                            TagRenderMode::Source,
                            palette,
                            wrap_w,
                        );
                        ui.label(job);
                    }
                });
        });

    ui.add_space(SPACE_MD);

    // 2. TARGET header with live character/line counter + length delta vs Source
    let (tgt_chars, tgt_lines) = dialogue_stats(&state.rows[idx].target);
    let delta_chars = tgt_chars as isize - src_chars as isize;
    let delta_label = format_length_delta(src_chars, tgt_chars);
    let delta_is_long = src_chars > 0 && delta_chars > 12 && (tgt_chars as f32 / src_chars as f32) > 1.30;
    let delta_color = if delta_is_long {
        palette.warning
    } else if delta_chars == 0 {
        palette.text_muted
    } else {
        palette.ok
    };

    egui::Sides::new().spacing(8.0).show(
        ui,
        |ui| {
            ui.label(
                RichText::new("TARGET")
                    .size(11.0)
                    .strong()
                    .color(palette.accent),
            );
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            egui::Frame::NONE
                .fill(if delta_is_long {
                    palette.warning_bg
                } else {
                    palette.bg_canvas
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if delta_is_long {
                        palette.warning
                    } else {
                        palette.border_subtle
                    },
                ))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(&delta_label)
                            .size(10.5)
                            .monospace()
                            .color(delta_color),
                    );
                })
                .response
                .on_hover_text(t(
                    lang,
                    "Character length difference vs Source (informational)",
                    "Selisih panjang karakter dibanding Source (informatif)",
                ));

            ui.label(
                RichText::new(format!("{tgt_chars} ch · {tgt_lines} ln"))
                    .size(11.0)
                    .monospace()
                    .color(palette.text_secondary),
            );
        },
    );

    ui.add_space(SPACE_XS);

    // Per-file + per-row unique TextEdit ID isolates cursor, scroll, and Ctrl+Z undo history per row.
    let editor_id = ui.make_persistent_id(("studio_target_textedit", &state.active_gmd, idx));
    let editor_focused = ui.memory(|m| m.has_focus(editor_id));
    let pal_copy = *palette;
    let source_for_layout = source_text.clone();
    let mut layouter = move |ui: &egui::Ui, string: &str, wrap_width: f32| {
        let job = build_highlighted_dialog_job(
            string,
            TagRenderMode::Target {
                source: &source_for_layout,
            },
            &pal_copy,
            wrap_width,
        );
        ui.fonts(|f| f.layout_job(job))
    };

    let mut output = ui
        .add_enabled_ui(!is_busy, |ui| {
            egui::Frame::NONE
                .fill(palette.bg_input)
                .stroke(Stroke::new(
                    if editor_focused { 1.5_f32 } else { 1.0_f32 },
                    if editor_focused {
                        palette.accent
                    } else {
                        palette.border_strong
                    },
                ))
                .corner_radius(CornerRadius::same(4))
                .show(ui, |ui| {
                    egui::TextEdit::multiline(&mut state.rows[idx].target)
                        .id(editor_id)
                        .frame(false)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::same(10))
                        .layouter(&mut layouter)
                        .show(ui)
                })
                .inner
        })
        .inner;

    if let Some(range) = output.cursor_range {
        let a = range.primary.ccursor.index;
        let b = range.secondary.ccursor.index;
        state.last_editor_cursor = Some((idx, a.min(b), a.max(b)));
    }

    if state.focus_target_editor {
        output.response.request_focus();
        state.focus_target_editor = false;
    }

    let mut target_changed = output.response.changed();
    let mut store_editor_state = false;

    // Convert any raw newline typed via plain Enter inside Target Editor into RE6's `[BR]` tag.
    if target_changed
        && (state.rows[idx].target.contains('\n') || state.rows[idx].target.contains('\r'))
    {
        let cur_char = output
            .cursor_range
            .map(|r| r.primary.ccursor.index)
            .unwrap_or_else(|| state.rows[idx].target.chars().count());
        let new_cursor = sanitize_target_newlines(&mut state.rows[idx].target, cur_char);
        state.last_editor_cursor = Some((idx, new_cursor, new_cursor));
        output.state.cursor.set_char_range(Some(
            egui::text::CCursorRange::one(egui::text::CCursor::new(new_cursor)),
        ));
        store_editor_state = true;
    }

    // Handle Insert [BR] (Ctrl+B / button) OR Quick Tag-Insert chip (replaces selected range cleanly!)
    let token_to_insert = if state.insert_br_trigger {
        state.insert_br_trigger = false;
        Some("[BR]".to_string())
    } else {
        state.insert_tag_token.take()
    };

    if let Some(token) = token_to_insert {
        let char_len = state.rows[idx].target.chars().count();
        let (start_char, end_char) = if let Some(range) = output.cursor_range {
            let a = range.primary.ccursor.index.min(char_len);
            let b = range.secondary.ccursor.index.min(char_len);
            (a.min(b), a.max(b))
        } else {
            state
                .last_editor_cursor
                .filter(|(row_i, _, _)| *row_i == idx)
                .map(|(_, s, e)| (s.min(char_len), e.min(char_len)))
                .unwrap_or((char_len, char_len))
        };

        let new_cursor =
            insert_token_replacing_range(&mut state.rows[idx].target, start_char, end_char, &token);
        state.last_editor_cursor = Some((idx, new_cursor, new_cursor));
        output.state.cursor.set_char_range(Some(
            egui::text::CCursorRange::one(egui::text::CCursor::new(new_cursor)),
        ));
        store_editor_state = true;
        output.response.request_focus();
        target_changed = true;
    }

    if store_editor_state {
        output.state.store(ui.ctx(), editor_id);
    }

    if target_changed {
        state.recompute_row_qa(idx);
    }

    // 3. Quick Tag-Insert Bar for all tags present in the current row's Source (+ extra/altered indicator)
    let tag_diff = compare_inline_tags(&source_text, &state.rows[idx].target);
    if !tag_diff.source_summary.is_empty() || !tag_diff.extra_or_altered.is_empty() {
        ui.add_space(SPACE_SM);
        let mut clicked_tag: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
            ui.label(
                RichText::new(t(lang, "ROW TAGS:", "TAG BARIS:"))
                    .size(10.5)
                    .strong()
                    .monospace()
                    .color(palette.text_muted),
            );
            for (tok, src_cnt, tgt_cnt) in &tag_diff.source_summary {
                let missing = src_cnt.saturating_sub(*tgt_cnt);
                let extra = tgt_cnt.saturating_sub(*src_cnt);
                let (label, fg, bg, border, tip) = if missing > 0 {
                    (
                        format!("+ {tok} (-{missing})"),
                        palette.tag_warn_fg,
                        palette.tag_warn_bg,
                        palette.warning,
                        t(
                            lang,
                            "Missing from Target: click to insert at cursor",
                            "Hilang di Target: klik untuk sisipkan di kursor",
                        ),
                    )
                } else if extra > 0 {
                    (
                        format!("{tok} (+{extra})"),
                        palette.tag_warn_fg,
                        palette.tag_warn_bg,
                        palette.warning,
                        t(
                            lang,
                            "Extra occurrences in Target compared to Source",
                            "Jumlah tag di Target melebihi Source",
                        ),
                    )
                } else {
                    (
                        format!("+ {tok}"),
                        palette.tag_tgt_fg,
                        palette.tag_tgt_bg,
                        palette.border_subtle,
                        t(
                            lang,
                            "Tag matched: click to insert another copy at cursor",
                            "Tag cocok: klik untuk menyisipkan lagi di kursor",
                        ),
                    )
                };

                let chip = egui::Button::new(
                    RichText::new(label)
                        .size(11.0)
                        .strong()
                        .monospace()
                        .color(fg),
                )
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, border))
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(0.0, 22.0));
                if ui.add_enabled(!is_busy, chip).on_hover_text(tip).clicked() {
                    clicked_tag = Some(tok.clone());
                }
            }

            // Highlight altered/unknown tags that appear in Target but NOT in Source at all
            for (tok, cnt) in &tag_diff.extra_or_altered {
                let in_source = tag_diff.source_summary.iter().any(|(s, _, _)| s == tok);
                if !in_source {
                    egui::Frame::NONE
                        .fill(palette.tag_err_bg)
                        .stroke(Stroke::new(1.0_f32, palette.error))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            let lbl = if *cnt > 1 {
                                format!("! {tok} x{cnt}")
                            } else {
                                format!("! {tok}")
                            };
                            ui.label(
                                RichText::new(lbl)
                                    .size(10.5)
                                    .strong()
                                    .monospace()
                                    .color(palette.tag_err_fg),
                            );
                        })
                        .response
                        .on_hover_text(t(
                            lang,
                            "Altered or unexpected tag in Target (not present in Source)",
                            "Tag berubah atau tidak terduga di Target (tidak ada di Source)",
                        ));
                }
            }
        });

        if let Some(tok) = clicked_tag {
            state.insert_tag_token = Some(tok);
        }
    }

    ui.add_space(SPACE_SM);

    // 4. Standardized 28px Editor Action Toolbar (4px grid)
    const EDITOR_BTN_H: f32 = 28.0;
    let is_modified = state.rows[idx].target != state.rows[idx].source;
    let toolbar_w = ui.available_width();
    let mut trigger_prev = false;
    let mut trigger_next = false;
    let mut trigger_br = false;
    let mut trigger_revert = false;
    let mut trigger_save_next = false;

    let sec_btn = |label: &str| {
        egui::Button::new(RichText::new(label).small().color(palette.text_primary))
            .fill(palette.bg_elevated)
            .stroke(Stroke::new(1.0_f32, palette.border_subtle))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(0.0, EDITOR_BTN_H))
    };

    if toolbar_w >= 340.0 {
        egui::Sides::new().spacing(8.0).height(EDITOR_BTN_H).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui
                    .add(sec_btn("< Prev"))
                    .on_hover_text(t(lang, "Previous row (Alt+Up)", "Baris sebelumnya (Alt+Up)"))
                    .clicked()
                {
                    trigger_prev = true;
                }
                if ui
                    .add(sec_btn("Next >"))
                    .on_hover_text(t(lang, "Next row (Alt+Down)", "Baris berikutnya (Alt+Down)"))
                    .clicked()
                {
                    trigger_next = true;
                }
                if ui
                    .add_enabled(!is_busy, sec_btn("+ [BR]"))
                    .on_hover_text(t(
                        lang,
                        "Insert [BR] line break tag at cursor (Ctrl+B)",
                        "Sisipkan tag baris baru [BR] di posisi kursor (Ctrl+B)",
                    ))
                    .clicked()
                {
                    trigger_br = true;
                }
                if is_modified
                    && ui
                        .add_enabled(!is_busy, sec_btn(t(lang, "Revert", "Kembalikan")))
                        .on_hover_text(t(
                            lang,
                            "Revert Target to original Source (Alt+R)",
                            "Kembalikan Target ke Source asli (Alt+R)",
                        ))
                        .clicked()
                {
                    trigger_revert = true;
                }
            },
            |ui| {
                let save_next_btn = egui::Button::new(
                    RichText::new(t(lang, "Save & Next", "Simpan & Lanjut"))
                        .small()
                        .strong()
                        .color(palette.btn_primary_fg),
                )
                .fill(palette.btn_primary_bg)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(0.0, EDITOR_BTN_H));
                if ui
                    .add_enabled(!is_busy, save_next_btn)
                    .on_hover_text(t(
                        lang,
                        "Confirm this row & jump to next untranslated (Ctrl+Enter)",
                        "Konfirmasi baris ini & lompat ke baris untranslated berikutnya (Ctrl+Enter)",
                    ))
                    .clicked()
                {
                    trigger_save_next = true;
                }
            },
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui.add(sec_btn("< Prev")).clicked() {
                trigger_prev = true;
            }
            if ui.add(sec_btn("Next >")).clicked() {
                trigger_next = true;
            }
            if ui.add_enabled(!is_busy, sec_btn("+ [BR]")).clicked() {
                trigger_br = true;
            }
            if is_modified
                && ui
                    .add_enabled(!is_busy, sec_btn(t(lang, "Revert", "Kembalikan")))
                    .clicked()
            {
                trigger_revert = true;
            }
        });
        ui.add_space(6.0);
        let save_next_btn = egui::Button::new(
            RichText::new(t(lang, "Save & Next", "Simpan & Lanjut"))
                .small()
                .strong()
                .color(palette.btn_primary_fg),
        )
        .fill(palette.btn_primary_bg)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(ui.available_width(), EDITOR_BTN_H));
        if ui
            .add_enabled(!is_busy, save_next_btn)
            .on_hover_text(t(
                lang,
                "Confirm this row & jump to next untranslated (Ctrl+Enter)",
                "Konfirmasi baris ini & lompat ke baris untranslated berikutnya (Ctrl+Enter)",
            ))
            .clicked()
        {
            trigger_save_next = true;
        }
    }

    if trigger_prev {
        state.select_prev_filtered();
    }
    if trigger_next {
        state.select_next_filtered();
    }
    if trigger_br {
        state.insert_br_trigger = true;
    }
    if trigger_revert {
        state.revert_selected_row();
    }
    if trigger_save_next {
        state.confirm_and_jump_next_untranslated();
    }
}

fn render_inline_qa(
    ui: &mut egui::Ui,
    state: &StudioState,
    idx: usize,
    palette: &StudioPalette,
) {
    // Active Row QA Issues (collapsible card, shown only when issues exist)
    let issues = &state.rows[idx].issues;
    if issues.is_empty() {
        return;
    }

    let has_err = issues.iter().any(|i| i.severity == QaSeverity::Error);
    let (bg, border, fg) = if has_err {
        (palette.error_bg, palette.error, palette.error)
    } else {
        (palette.warning_bg, palette.warning, palette.warning)
    };

    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(format!("INLINE QA ({})", issues.len()))
                    .size(11.0)
                    .strong()
                    .monospace()
                    .color(fg),
            )
            .id_salt("inspector_card_qa")
            .default_open(true)
            .show(ui, |ui| {
                ui.add_space(4.0);
                for issue in issues {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("[{}]", issue.code))
                                .size(11.0)
                                .strong()
                                .monospace()
                                .color(fg),
                        );
                        ui.label(
                            RichText::new(&issue.message)
                                .small()
                                .color(palette.text_primary),
                        );
                    });
                }
            });
        });
}

/// Returns `(visible_char_count_without_BR, dialogue_line_count)` for RE6 dialogue strings.
pub fn dialogue_stats(text: &str) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let br_count = text.matches("[BR]").count();
    let visible_chars = text.chars().count().saturating_sub(br_count * 4);
    (visible_chars, br_count + 1)
}

/// Formats Target vs Source character length delta concisely (`0`, `+4 (+18%)`, `-3 (-12%)`).
pub fn format_length_delta(src_chars: usize, tgt_chars: usize) -> String {
    let diff = tgt_chars as isize - src_chars as isize;
    if diff == 0 {
        return "Δ 0".to_string();
    }
    if src_chars == 0 {
        return format!("Δ +{diff}");
    }
    let pct = ((diff as f32 / src_chars as f32) * 100.0).round() as isize;
    if diff > 0 {
        format!("Δ +{diff} (+{pct}%)")
    } else {
        format!("Δ {diff} ({pct}%)")
    }
}

/// Converts raw `\r\n` / `\n` / `\r` line breaks into `[BR]` and adjusts the char cursor accordingly.
pub fn sanitize_target_newlines(text: &mut String, cursor_char: usize) -> usize {
    let mut out = String::with_capacity(text.len() + 8);
    let mut new_cursor = cursor_char;
    let mut chars = text.chars().enumerate().peekable();
    let mut delta: isize = 0;

    while let Some((i, ch)) = chars.next() {
        if ch == '\r' {
            let consumed_lf = chars.peek().is_some_and(|(_, next)| *next == '\n');
            if consumed_lf {
                chars.next();
            }
            out.push_str("[BR]");
            if i < cursor_char {
                delta += if consumed_lf { 2 } else { 3 };
            }
        } else if ch == '\n' {
            out.push_str("[BR]");
            if i < cursor_char {
                delta += 3;
            }
        } else {
            out.push(ch);
        }
    }

    *text = out;
    let max_chars = text.chars().count();
    new_cursor = ((new_cursor as isize + delta).max(0) as usize).min(max_chars);
    new_cursor
}

/// Replaces the selected char range `[start_char..end_char]` with `token` and returns the new char cursor.
pub fn insert_token_replacing_range(
    text: &mut String,
    start_char: usize,
    end_char: usize,
    token: &str,
) -> usize {
    let total = text.chars().count();
    let a = start_char.min(end_char).min(total);
    let b = start_char.max(end_char).min(total);
    let byte_a = char_to_byte_index(text, a);
    let byte_b = char_to_byte_index(text, b);
    text.replace_range(byte_a..byte_b, token);
    a + token.chars().count()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn insert_br_at_char(text: &mut String, char_idx: usize) -> usize {
    insert_token_replacing_range(text, char_idx, char_idx, "[BR]")
}

fn char_to_byte_index(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}
