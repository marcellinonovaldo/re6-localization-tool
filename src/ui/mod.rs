pub mod explorer;
pub mod inspector;
pub mod status_bar;
pub mod table;
pub mod top_bar;

use eframe::egui::{self, Key, Modifiers, RichText, Vec2};

use crate::gmd_core::LogLevel;
use crate::i18n::{t, UiLang};
use crate::state::{file_name_display, DiscardTarget, PendingAction, RowFilter, StudioState};
use crate::theme::{apply_studio_theme, StudioPalette};

pub struct StudioApp {
    state: StudioState,
    palette: StudioPalette,
}

impl StudioApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let state = StudioState::default();
        let palette = apply_studio_theme(&cc.egui_ctx);
        Self { state, palette }
    }

    /// Keyboard-first CAT workflow shortcuts.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let modal_open = self.state.pending_confirmation.is_some()
            || self.state.show_shortcuts_modal
            || self.state.show_about_modal
            || self.state.show_find_replace_modal;

        // Only consume Escape when a modal is open so dropdown menus & TextEdits keep native Escape.
        if modal_open {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                if self.state.pending_confirmation.is_some() {
                    self.state.pending_confirmation = None;
                    self.state
                        .push_log(LogLevel::Info, "Aksi dibatalkan oleh pengguna.");
                } else if self.state.show_find_replace_modal {
                    self.state.show_find_replace_modal = false;
                } else if self.state.show_shortcuts_modal {
                    self.state.show_shortcuts_modal = false;
                } else if self.state.show_about_modal {
                    self.state.show_about_modal = false;
                }
            }
            return;
        }

        let any_text_focused = ctx.wants_keyboard_input();
        let has_rows = !self.state.rows.is_empty();

        ctx.input_mut(|i| {
            // Ctrl+\ -> toggle Explorer
            if i.consume_key(Modifiers::COMMAND, Key::Backslash) {
                self.state.show_explorer = !self.state.show_explorer;
            }
            // Ctrl+L -> toggle Log Drawer
            if i.consume_key(Modifiers::COMMAND, Key::L) {
                self.state.toggle_log_drawer();
            }

            if !has_rows {
                return;
            }

            // Ctrl+F -> focus search box
            if i.consume_key(Modifiers::COMMAND, Key::F) {
                self.state.focus_search_box = true;
            }
            // Ctrl+H -> open Find & Replace modal
            if !self.state.is_busy && i.consume_key(Modifiers::COMMAND, Key::H) {
                self.state.show_find_replace_modal = true;
            }
            // Ctrl+S -> save project directly as .GMD (blocked while background worker is busy)
            if !self.state.is_busy && i.consume_key(Modifiers::COMMAND, Key::S) {
                self.state.request_rebuild_active(ctx.clone());
            }
            // Ctrl+E -> focus Target Editor
            if i.consume_key(Modifiers::COMMAND, Key::E) {
                self.state.show_inspector = true;
                self.state.focus_target_editor = true;
            }
            // Ctrl+B -> insert [BR] (only when a row is selected and worker is idle)
            if !self.state.is_busy
                && self.state.selected_row.is_some()
                && i.consume_key(Modifiers::COMMAND, Key::B)
            {
                self.state.show_inspector = true;
                self.state.insert_br_trigger = true;
            }
            // Ctrl+Enter -> confirm row & jump to next untranslated
            if !self.state.is_busy && i.consume_key(Modifiers::COMMAND, Key::Enter) {
                self.state.show_inspector = true;
                self.state.confirm_and_jump_next_untranslated();
            }
            // Alt+Up / Alt+Down -> navigate table rows even while typing in Target Editor
            if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
                self.state.select_next_filtered();
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                self.state.select_prev_filtered();
            }
            // Alt+R -> revert active row to source
            if !self.state.is_busy && i.consume_key(Modifiers::ALT, Key::R) {
                self.state.revert_selected_row();
            }
            // Ctrl+1..4 -> instant filter switches
            if i.consume_key(Modifiers::COMMAND, Key::Num1) {
                self.state.row_filter = RowFilter::All;
            }
            if i.consume_key(Modifiers::COMMAND, Key::Num2) {
                self.state.row_filter = RowFilter::Untranslated;
            }
            if i.consume_key(Modifiers::COMMAND, Key::Num3) {
                self.state.row_filter = RowFilter::Edited;
            }
            if i.consume_key(Modifiers::COMMAND, Key::Num4) {
                self.state.row_filter = RowFilter::Warning;
            }

            // When not typing inside an input widget, plain Up/Down/Enter navigate effortlessly
            if !any_text_focused {
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    self.state.select_next_filtered();
                }
                if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    self.state.select_prev_filtered();
                }
                if i.consume_key(Modifiers::NONE, Key::Enter) && self.state.selected_row.is_some() {
                    self.state.show_inspector = true;
                    self.state.focus_target_editor = true;
                }
            }
        });
    }

    fn render_confirmation_modal(&mut self, ctx: &egui::Context) {
        let Some(action) = self.state.pending_confirmation.clone() else {
            return;
        };
        let lang = self.state.ui_lang;

        let mut proceed = false;
        let mut save_and_proceed = false;
        let mut cancel = false;

        let modal_title = match &action {
            PendingAction::ConfirmExtractOverwrite { .. } => {
                t(lang, "Confirm Overwrite .TXT", "Konfirmasi Timpa File .TXT")
            }
            PendingAction::ConfirmBatchExtractOverwrite { .. } => {
                t(lang, "Confirm Batch Extract", "Konfirmasi Batch Extract")
            }
            PendingAction::ConfirmRestoreBackup { .. } => {
                t(lang, "Confirm Restore Backup", "Konfirmasi Restore Backup")
            }
            PendingAction::ConfirmBatchRestore { .. } => {
                t(lang, "Confirm Batch Restore", "Konfirmasi Batch Restore")
            }
            PendingAction::ConfirmDiscardUnsaved { .. } => {
                t(lang, "Unsaved Changes", "Perubahan Belum Disimpan")
            }
            _ => t(lang, "Pointer Validation Warning", "Konfirmasi Validasi Pointer"),
        };
        let confirm_btn_label = match &action {
            PendingAction::ConfirmExtractOverwrite { .. } => {
                t(lang, "Overwrite & Extract", "Timpa & Ekstrak")
            }
            PendingAction::ConfirmBatchExtractOverwrite { .. } => {
                t(lang, "Overwrite All & Extract", "Timpa Semua & Ekstrak")
            }
            PendingAction::ConfirmRestoreBackup { .. } => {
                t(lang, "Restore Backup", "Pulihkan Backup")
            }
            PendingAction::ConfirmBatchRestore { .. } => {
                t(lang, "Restore All", "Pulihkan Semua")
            }
            PendingAction::ConfirmDiscardUnsaved { .. } => {
                t(lang, "Discard Changes", "Buang Perubahan")
            }
            _ => t(lang, "Continue Rebuild", "Tetap Lanjutkan Rebuild"),
        };

        egui::Window::new(modal_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                match &action {
                    PendingAction::SingleRebuild {
                        gmd_path,
                        valid_pointers,
                        text_count,
                        source_label,
                        ..
                    } => {
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                t(lang, "Text count mismatch in", "Jumlah teks tidak cocok pada"),
                                file_name_display(gmd_path)
                            ))
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        ui.label(format!(
                            "{}: {source_label}",
                            t(lang, "Text source", "Sumber teks")
                        ));
                        ui.label(format!(
                            "{}: {valid_pointers}",
                            t(lang, "Valid pointers", "Pointer valid")
                        ));
                        ui.label(format!(
                            "{}: {text_count}",
                            t(lang, "Text entries", "Jumlah teks")
                        ));
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "If fewer texts are provided, remaining valid pointers stay unchanged. Extra texts will not be referenced by pointers.",
                                "Jika jumlah teks lebih sedikit, sisa pointer valid tidak diubah. Jika lebih banyak, kelebihan teks tidak dirujuk pointer.",
                            ))
                            .small()
                            .color(self.palette.text_secondary),
                        );
                    }
                    PendingAction::BatchRebuild { mismatches, .. } => {
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!(
                                    "Found {} batch files where text count != valid pointers:",
                                    mismatches.len()
                                ),
                                UiLang::Id => format!(
                                    "Ditemukan {} file batch dengan jumlah teks != pointer valid:",
                                    mismatches.len()
                                ),
                            })
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                            for m in mismatches {
                                ui.label(
                                    RichText::new(format!(
                                        "- {}: {} {} vs {} {}",
                                        m.file_name,
                                        m.text_count,
                                        t(lang, "texts", "teks"),
                                        m.valid_pointers,
                                        t(lang, "valid pointers", "pointer valid")
                                    ))
                                    .monospace()
                                    .small(),
                                );
                            }
                        });
                    }
                    PendingAction::ConfirmExtractOverwrite { gmd_path, txt_path } => {
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!(
                                    "Extracting {} will overwrite {}",
                                    file_name_display(gmd_path),
                                    file_name_display(txt_path)
                                ),
                                UiLang::Id => format!(
                                    "Ekstrak {} akan menimpa {}",
                                    file_name_display(gmd_path),
                                    file_name_display(txt_path)
                                ),
                            })
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "A companion .txt already exists or there are unsaved changes. Extracting will rewrite .txt from disk .gmd and reload the table.",
                                "File .txt pendamping sudah ada atau ada perubahan yang belum disimpan. Ekstrak akan menulis ulang .txt dari isi .gmd di disk dan memuat ulang tabel.",
                            ))
                            .small()
                            .color(self.palette.text_secondary),
                        );
                    }
                    PendingAction::ConfirmBatchExtractOverwrite {
                        files,
                        existing_txt_count,
                    } => {
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!(
                                    "Batch Extract ({} files) will overwrite {} existing .txt files.",
                                    files.len(),
                                    existing_txt_count
                                ),
                                UiLang::Id => format!(
                                    "Batch Extract ({} file) akan menimpa {} file .txt yang sudah ada.",
                                    files.len(),
                                    existing_txt_count
                                ),
                            })
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "Translations in companion .txt files that have not been saved into .gmd will be overwritten by the current .gmd contents on disk.",
                                "Terjemahan di file .txt pendamping yang belum disimpan ke .gmd akan tertimpa oleh teks dari file .gmd di disk.",
                            ))
                            .small()
                            .color(self.palette.text_secondary),
                        );
                    }
                    PendingAction::ConfirmRestoreBackup { gmd_path } => {
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!(
                                    "Restore {} from its .gmd.bak backup?",
                                    file_name_display(gmd_path)
                                ),
                                UiLang::Id => format!(
                                    "Pulihkan {} dari file .gmd.bak?",
                                    file_name_display(gmd_path)
                                ),
                            })
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "The current .gmd file will be overwritten by the original backup and reloaded (unsaved editor changes will be lost).",
                                "File .gmd saat ini akan ditimpa dengan backup asli dan tabel akan dimuat ulang (perubahan belum disimpan di editor akan hilang).",
                            ))
                            .small()
                            .color(self.palette.text_secondary),
                        );
                    }
                    PendingAction::ConfirmBatchRestore { files } => {
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!(
                                    "Restore {} .gmd files from their .gmd.bak backups?",
                                    files.len()
                                ),
                                UiLang::Id => format!(
                                    "Pulihkan {} file .gmd dari salinan .gmd.bak?",
                                    files.len()
                                ),
                            })
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "All .gmd files with a .gmd.bak backup will be restored to their original version and the active file will reload.",
                                "Seluruh file .gmd yang memiliki .gmd.bak akan dikembalikan ke versi asli dan file aktif akan dimuat ulang.",
                            ))
                            .small()
                            .color(self.palette.text_secondary),
                        );
                    }
                    PendingAction::ConfirmDiscardUnsaved { target } => {
                        let active_name = self
                            .state
                            .active_gmd
                            .as_deref()
                            .map(file_name_display)
                            .unwrap_or_else(|| t(lang, "active file", "file aktif").to_string());
                        let next_desc = match target {
                            DiscardTarget::OpenGmd { path, .. } => format!(
                                "{} {}",
                                t(lang, "opening", "membuka"),
                                file_name_display(path)
                            ),
                            DiscardTarget::CloseActive => {
                                t(lang, "closing the active file", "menutup file aktif").to_string()
                            }
                            DiscardTarget::ExitApp => {
                                t(lang, "exiting the application", "keluar dari aplikasi")
                                    .to_string()
                            }
                            DiscardTarget::RebuildFromTxt(p) => format!(
                                "{} {}",
                                t(lang, "rebuilding from", "rebuild dari"),
                                file_name_display(p)
                            ),
                            DiscardTarget::BatchRebuild => {
                                t(lang, "running Batch Rebuild", "menjalankan Batch Rebuild")
                                    .to_string()
                            }
                        };
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!("{active_name} has unsaved changes."),
                                UiLang::Id => {
                                    format!("{active_name} memiliki perubahan yang belum disimpan.")
                                }
                            })
                            .strong()
                            .color(self.palette.warning),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!(
                                    "Save changes to .gmd first or discard them before {next_desc}?"
                                ),
                                UiLang::Id => format!(
                                    "Simpan perubahan ke .gmd terlebih dahulu atau buang sebelum {next_desc}?"
                                ),
                            })
                            .small()
                            .color(self.palette.text_secondary),
                        );
                    }
                }

                ui.add_space(12.0);
                let busy = self.state.is_busy;
                ui.horizontal(|ui| {
                    if matches!(action, PendingAction::ConfirmDiscardUnsaved { .. }) {
                        let save_btn = egui::Button::new(
                            RichText::new(t(
                                lang,
                                "Save .GMD & Continue",
                                "Simpan .GMD & Lanjutkan",
                            ))
                            .strong()
                            .color(self.palette.btn_primary_fg),
                        )
                        .fill(self.palette.btn_primary_bg)
                        .stroke(egui::Stroke::NONE);
                        if ui.add_enabled(!busy, save_btn).clicked() {
                            save_and_proceed = true;
                        }
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                RichText::new(confirm_btn_label)
                                    .strong()
                                    .color(self.palette.warning),
                            ),
                        )
                        .clicked()
                    {
                        proceed = true;
                    }
                    if ui.button(t(lang, "Cancel", "Batal")).clicked() {
                        cancel = true;
                    }
                });
            });

        if cancel {
            self.state.pending_confirmation = None;
            self.state
                .push_log(LogLevel::Info, "Action cancelled by user.");
        } else if save_and_proceed {
            self.state.pending_confirmation = None;
            if let PendingAction::ConfirmDiscardUnsaved { target } = action {
                if self.state.save_project_gmd_sync() {
                    self.state.execute_discard_target(ctx.clone(), target);
                }
            }
        } else if proceed {
            self.state.pending_confirmation = None;
            match action {
                PendingAction::SingleRebuild {
                    gmd_path,
                    texts,
                    sync_companion_txt,
                    ..
                } => self.state.execute_single_rebuild(
                    ctx.clone(),
                    gmd_path,
                    texts,
                    sync_companion_txt,
                ),
                PendingAction::BatchRebuild { files, .. } => {
                    self.state.execute_batch_rebuild(ctx.clone(), files)
                }
                PendingAction::ConfirmExtractOverwrite { gmd_path, txt_path } => {
                    self.state
                        .execute_extract_active(ctx.clone(), gmd_path, txt_path)
                }
                PendingAction::ConfirmBatchExtractOverwrite { files, .. } => {
                    self.state.execute_batch_extract(ctx.clone(), files)
                }
                PendingAction::ConfirmRestoreBackup { gmd_path } => {
                    self.state
                        .execute_restore_active_backup(ctx.clone(), gmd_path)
                }
                PendingAction::ConfirmBatchRestore { files } => {
                    self.state.execute_batch_restore(ctx.clone(), files)
                }
                PendingAction::ConfirmDiscardUnsaved { target } => {
                    self.state.execute_discard_target(ctx.clone(), target)
                }
            }
        }
    }

    fn render_shortcuts_modal(&mut self, ctx: &egui::Context) {
        if !self.state.show_shortcuts_modal {
            return;
        }
        let lang = self.state.ui_lang;
        let mut open = true;
        egui::Window::new(t(lang, "Keyboard Shortcuts", "Pintasan Keyboard"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts_grid")
                    .striped(true)
                    .spacing([18.0, 6.0])
                    .show(ui, |ui| {
                        let items = [
                            (
                                "Up / Down  or  Alt+Up / Down",
                                t(lang, "Navigate table rows", "Navigasi baris tabel"),
                            ),
                            (
                                "Enter  or  Ctrl+E",
                                t(lang, "Focus Target Editor", "Fokus ke Target Editor"),
                            ),
                            (
                                "Ctrl+Enter",
                                t(
                                    lang,
                                    "Confirm row & jump to next untranslated",
                                    "Konfirmasi baris & lompat ke Untranslated berikutnya",
                                ),
                            ),
                            (
                                "Ctrl+B",
                                t(
                                    lang,
                                    "Insert [BR] tag at cursor",
                                    "Sisipkan tag [BR] pada posisi kursor",
                                ),
                            ),
                            (
                                "Alt+R",
                                t(
                                    lang,
                                    "Revert active Target to original Source",
                                    "Kembalikan Target baris aktif ke Source asli",
                                ),
                            ),
                            (
                                "Ctrl+S",
                                t(
                                    lang,
                                    "Save Project (.GMD)",
                                    "Simpan Proyek (.GMD)",
                                ),
                            ),
                            (
                                "Ctrl+F",
                                t(lang, "Focus table search box", "Fokus ke kolom pencarian tabel"),
                            ),
                            (
                                "Ctrl+H",
                                t(
                                    lang,
                                    "Open Find & Replace in Target column",
                                    "Buka Cari & Ganti pada kolom Target",
                                ),
                            ),
                            (
                                "Ctrl+1 / 2 / 3 / 4",
                                t(
                                    lang,
                                    "Quick filter: All / Untranslated / Edited / Warning",
                                    "Filter: All / Untranslated / Edited / Warning",
                                ),
                            ),
                            (
                                "Ctrl+\\",
                                t(
                                    lang,
                                    "Toggle Project Explorer",
                                    "Tampilkan / Sembunyikan Project Explorer",
                                ),
                            ),
                            (
                                "Ctrl+L",
                                t(
                                    lang,
                                    "Toggle Log Drawer",
                                    "Tampilkan / Sembunyikan Panel Log",
                                ),
                            ),
                        ];
                        for (key, desc) in items {
                            ui.label(
                                RichText::new(key)
                                    .monospace()
                                    .small()
                                    .color(self.palette.accent),
                            );
                            ui.label(RichText::new(desc).small());
                            ui.end_row();
                        }
                    });
            });
        if !open {
            self.state.show_shortcuts_modal = false;
        }
    }

    fn render_find_replace_modal(&mut self, ctx: &egui::Context) {
        if !self.state.show_find_replace_modal {
            return;
        }
        let lang = self.state.ui_lang;
        let mut open = true;
        egui::Window::new(t(lang, "Find & Replace (Target)", "Cari & Ganti (Target)"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                egui::Grid::new("find_replace_grid")
                    .num_columns(2)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new(t(lang, "Find:", "Cari:")).strong());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.state.fr_find)
                                .desired_width(280.0)
                                .hint_text(t(
                                    lang,
                                    "Text to find in Target column...",
                                    "Teks yang dicari di kolom Target...",
                                )),
                        );
                        ui.end_row();

                        ui.label(RichText::new(t(lang, "Replace:", "Ganti:")).strong());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.state.fr_replace)
                                .desired_width(280.0)
                                .hint_text(t(lang, "Replacement text...", "Teks pengganti...")),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut self.state.fr_case_sensitive,
                        t(lang, "Case sensitive", "Peka huruf besar/kecil"),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (matches, rows) = self.state.find_replace_match_summary();
                        ui.label(
                            RichText::new(match lang {
                                UiLang::En => format!("{matches} matches in {rows} rows"),
                                UiLang::Id => format!("{matches} kecocokan di {rows} baris"),
                            })
                            .small()
                            .monospace()
                            .color(self.palette.text_secondary),
                        );
                    });
                });

                ui.add_space(10.0);
                let has_query = !self.state.fr_find.is_empty();
                let can_replace = has_query && !self.state.is_busy;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            has_query,
                            egui::Button::new(t(lang, "Find Next", "Cari Berikutnya")),
                        )
                        .clicked()
                    {
                        self.state.find_next_in_target();
                    }
                    if ui
                        .add_enabled(can_replace, egui::Button::new(t(lang, "Replace", "Ganti")))
                        .clicked()
                    {
                        self.state.replace_in_selected_row();
                    }
                    let replace_all_btn = egui::Button::new(
                        RichText::new(t(lang, "Replace All", "Ganti Semua"))
                            .strong()
                            .color(self.palette.btn_primary_fg),
                    )
                    .fill(self.palette.btn_primary_bg)
                    .stroke(egui::Stroke::NONE);
                    if ui.add_enabled(can_replace, replace_all_btn).clicked() {
                        self.state.replace_all_in_active_file();
                    }
                    if ui.button(t(lang, "Close (Esc)", "Tutup (Esc)")).clicked() {
                        self.state.show_find_replace_modal = false;
                    }
                });
            });
        if !open {
            self.state.show_find_replace_modal = false;
        }
    }

    fn render_about_modal(&mut self, ctx: &egui::Context) {
        if !self.state.show_about_modal {
            return;
        }
        let lang = self.state.ui_lang;
        let mut open = true;
        egui::Window::new(t(
            lang,
            "About RE6 Localization Tool",
            "Tentang RE6 Localization Tool",
        ))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(400.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new("RE6 Localization Tool")
                        .size(16.0)
                        .strong()
                        .color(self.palette.accent),
                );
                ui.label(
                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .small()
                        .monospace()
                        .color(self.palette.text_muted),
                );
            });
            ui.add_space(10.0);
            ui.label(t(
                lang,
                "Desktop localization tool for Resident Evil 6 (.gmd). Extract text, edit side-by-side with inline QA, and rebuild .gmd files safely with automatic backup.",
                "Alat lokalisasi desktop untuk Resident Evil 6 (.gmd). Ekstrak teks, edit side-by-side dengan QA otomatis, dan rebuild file .gmd secara aman dengan backup otomatis.",
            ));
            ui.add_space(10.0);
            ui.label(
                RichText::new(t(
                    lang,
                    "Created by Marcellino Novaldo (misasajin) · Built with Rust + egui",
                    "Dibuat oleh Marcellino Novaldo (misasajin) · Built with Rust + egui",
                ))
                .small()
                .color(self.palette.text_muted),
            );
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(t(lang, "Keyboard Shortcuts", "Pintasan Keyboard"))
                    .clicked()
                {
                    self.state.show_about_modal = false;
                    self.state.show_shortcuts_modal = true;
                }
                if ui.button(t(lang, "Close (Esc)", "Tutup (Esc)")).clicked() {
                    self.state.show_about_modal = false;
                }
            });
        });
        if !open {
            self.state.show_about_modal = false;
        }
    }
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Intercept OS window close button (`X`) when active file has unsaved edits.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.state.allow_exit_without_prompt
            && self.state.active_gmd.is_some()
            && self.state.active_is_dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.state.pending_confirmation = Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::ExitApp,
            });
        }

        self.state.poll_worker(ctx);
        self.handle_shortcuts(ctx);

        // 1. Desktop Menu Navbar + Slim Action Strip
        top_bar::render_top_bar(ctx, &mut self.state, &self.palette);

        // 2. Thin Bottom Status Bar + Collapsible Log Drawer (hidden by default)
        status_bar::render_status_bar_and_log_drawer(ctx, &mut self.state, &self.palette);

        // 3. Collapsible Left Pane: Project Explorer
        explorer::render_explorer_pane(ctx, &mut self.state, &self.palette);

        // 4. Fixed Right Pane: Inspector & Editor
        inspector::render_inspector_pane(ctx, &mut self.state, &self.palette);

        // 5. Full-Bleed Center Main Pane: 100% Width Responsive Translation Table
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(self.palette.bg_canvas)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ctx, |ui| {
                table::render_translation_table(ui, ctx, &mut self.state, &self.palette);
            });

        // Modals
        self.render_confirmation_modal(ctx);
        self.render_find_replace_modal(ctx);
        self.render_shortcuts_modal(ctx);
        self.render_about_modal(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gmd_core::{EntryStatus, GmdHeaderInfo, DECODING_ERROR_PLACEHOLDER};
    use crate::state::TranslationRow;
    use std::path::PathBuf;

    fn sample_loaded_state() -> StudioState {
        let mut state = StudioState::default();
        state.active_gmd = Some(PathBuf::from("msg_sample.gmd"));
        state.active_header = Some(GmdHeaderInfo {
            total_pointers: 5,
            valid_pointers: 4,
            invalid_pointers: 1,
            pointer_block_size: 20,
            text_block_offset: 48,
            stored_text_block_size: 120,
            file_size: 168,
        });
        state.rows = vec![
            TranslationRow {
                index: 0,
                pointer_index: 0,
                relative_offset: 0,
                absolute_offset: 48,
                raw_status: EntryStatus::Ok,
                source: "Leon joined DSO.[BR]Stay sharp!".to_string(),
                target: "Leon bergabung dengan DSO.[BR]Tetap waspada!".to_string(),
                saved_target: "Leon joined DSO.[BR]Stay sharp!".to_string(),
                confirmed: true,
                issues: Vec::new(),
            },
            TranslationRow {
                index: 1,
                pointer_index: 2,
                relative_offset: 32,
                absolute_offset: 80,
                raw_status: EntryStatus::Ok,
                source: "Use Green Herb.[BR]Now!".to_string(),
                target: "Gunakan Herbal Hijau.".to_string(), // Missing [BR] QA warning
                saved_target: "Use Green Herb.[BR]Now!".to_string(),
                confirmed: false,
                issues: Vec::new(),
            },
            TranslationRow {
                index: 2,
                pointer_index: 3,
                relative_offset: 64,
                absolute_offset: 112,
                raw_status: EntryStatus::DecodingError,
                source: DECODING_ERROR_PLACEHOLDER.to_string(),
                target: DECODING_ERROR_PLACEHOLDER.to_string(),
                saved_target: DECODING_ERROR_PLACEHOLDER.to_string(),
                confirmed: false,
                issues: Vec::new(),
            },
            TranslationRow {
                index: 3,
                pointer_index: 4,
                relative_offset: 96,
                absolute_offset: 144,
                raw_status: EntryStatus::Ok,
                source: String::new(),
                target: String::new(),
                saved_target: String::new(),
                confirmed: false,
                issues: Vec::new(),
            },
        ];
        state.selected_row = Some(0);
        state.recompute_all_qa();
        state
    }

    #[test]
    fn studio_ui_renders_loaded_gmd_without_panicking() {
        use crate::state::WorkspaceMode;

        let ctx = egui::Context::default();
        let mut state = sample_loaded_state();
        let palette = apply_studio_theme(&ctx);

        let configs = [
            (UiLang::En, WorkspaceMode::Single, false, 1920.0, 1080.0), // Full-size 1080p English default
            (UiLang::Id, WorkspaceMode::Single, true, 960.0, 620.0),    // Min width Indonesian + Log Drawer
            (UiLang::En, WorkspaceMode::Batch, false, 960.0, 620.0),    // Min width Batch English
        ];

        for (lang, mode, show_logs, width, height) in configs {
            state.ui_lang = lang;
            state.workspace_mode = mode;
            state.show_log_drawer = show_logs;

            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            };

            let _ = ctx.run(input, |ctx| {
                top_bar::render_top_bar(ctx, &mut state, &palette);
                status_bar::render_status_bar_and_log_drawer(ctx, &mut state, &palette);
                explorer::render_explorer_pane(ctx, &mut state, &palette);
                inspector::render_inspector_pane(ctx, &mut state, &palette);
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(palette.bg_canvas)
                            .inner_margin(egui::Margin::ZERO),
                    )
                    .show(ctx, |ui| {
                        table::render_translation_table(ui, ctx, &mut state, &palette);
                    });
            });
        }
    }

    #[test]
    fn insert_br_at_char_respects_utf8_cursor_and_advances() {
        let mut s = "Halo 世界!".to_string();
        // Insert right after "Halo " (char index 5)
        let next_pos = inspector::insert_br_at_char(&mut s, 5);
        assert_eq!(s, "Halo [BR]世界!");
        assert_eq!(next_pos, 9);

        // Clamps out-of-range cursor safely to end
        let end_pos = inspector::insert_br_at_char(&mut s, 999);
        assert_eq!(s, "Halo [BR]世界![BR]");
        assert_eq!(end_pos, 16);
    }

    #[test]
    fn export_txt_as_copy_preserves_dirty_state_while_companion_save_syncs() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("gmd_re6_export_test_{unique}"));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let mut state = sample_loaded_state();
        state.active_gmd = Some(temp_dir.join("msg_sample.gmd"));
        assert!(state.active_is_dirty());

        // Save As to a separate copy must NOT clear dirty state
        let draft_copy = temp_dir.join("draft_copy.txt");
        state.export_target_to_txt(Some(draft_copy.clone()));
        assert!(draft_copy.exists());
        assert!(state.active_is_dirty());

        // Save to companion `.txt` MUST mark file synced
        state.export_target_to_txt(None);
        assert!(temp_dir.join("msg_sample.txt").exists());
        assert!(!state.active_is_dirty());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn row_cache_auto_invalidates_on_filter_search_and_edit() {
        let mut state = sample_loaded_state();

        let m = state.row_metrics();
        assert_eq!(m.translatable, 3);
        assert_eq!(m.warnings, 2); // row 1 missing [BR], row 2 decoding error
        assert_eq!(state.cached_filtered().len(), 4);

        // Changing search_query updates cached filter automatically
        state.search_query = "herbal".to_string();
        state.ensure_row_cache();
        assert_eq!(state.cached_filtered(), &[1]);

        // Changing row_filter updates cached filter automatically
        state.search_query.clear();
        state.row_filter = RowFilter::Warning;
        state.ensure_row_cache();
        assert_eq!(state.cached_filtered(), &[1, 2]);

        // Fixing row 1's missing [BR] updates cached warning counter immediately
        state.rows[1].target = "Gunakan Herbal Hijau.[BR]Sekarang!".to_string();
        state.recompute_row_qa(1);
        assert_eq!(state.row_metrics().warnings, 1);
        assert_eq!(state.cached_filtered(), &[2]);
    }

    #[test]
    fn reload_same_file_preserves_selected_row_and_confirmed_marks() {
        let mut state = sample_loaded_state();
        let path = state.active_gmd.clone().unwrap();
        let header = state.active_header.clone().unwrap();

        // Confirm row 2 (even though target == source) and position cursor on row 2
        state.rows[2].confirmed = true;
        state.selected_row = Some(2);
        state.search_query = "error".to_string();

        // Simulate Rebuild reload of the SAME file where disk gives confirmed=false for target==source
        let mut reloaded_rows = state.rows.clone();
        reloaded_rows[2].confirmed = false;
        state.apply_document_loaded(path, header.clone(), reloaded_rows.clone(), true, true);

        assert_eq!(state.selected_row, Some(2));
        assert!(!state.scroll_to_selected);
        assert!(state.rows[2].confirmed);
        assert_eq!(state.search_query, "error");

        // Opening a DIFFERENT file resets selection, scroll, and search cleanly
        state.apply_document_loaded(
            PathBuf::from("other_file.gmd"),
            header,
            reloaded_rows,
            false,
            false,
        );
        assert_eq!(state.selected_row, Some(0));
        assert!(state.scroll_to_selected);
        assert!(state.search_query.is_empty());
    }

    #[test]
    fn jump_next_untranslated_respects_active_search_query() {
        let mut state = sample_loaded_state();
        // Make row 1 untranslated and row 2 untranslated
        state.rows[1].target = state.rows[1].source.clone();
        state.rows[1].confirmed = false;
        state.rows[2].confirmed = false;
        state.recompute_all_qa();

        state.selected_row = Some(0);
        state.row_filter = RowFilter::Edited;
        state.search_query = "decoding".to_string();
        state.jump_next_untranslated(Some(0));

        // Must jump directly to row 2 (matching "decoding") and reset Edited filter so row 2 is visible
        assert_eq!(state.selected_row, Some(2));
        assert_eq!(state.row_filter, RowFilter::All);
        state.ensure_row_cache();
        assert!(state.cached_filtered().contains(&2));
    }

    #[test]
    fn sanitize_target_newlines_converts_enter_to_br_and_tracks_cursor() {
        let mut s = "Halo\nDunia".to_string();
        // Cursor right after `\n` (char index 5) -> after converting `\n` to `[BR]`, cursor advances +3 to 8
        let next_cur = inspector::sanitize_target_newlines(&mut s, 5);
        assert_eq!(s, "Halo[BR]Dunia");
        assert_eq!(next_cur, 8);

        let mut crlf = "A\r\nB".to_string();
        let cur2 = inspector::sanitize_target_newlines(&mut crlf, 3);
        assert_eq!(crlf, "A[BR]B");
        assert_eq!(cur2, 5);
    }

    #[test]
    fn poll_worker_recovers_on_disconnect_and_keeps_atomic_post_action() {
        use crate::state::{BatchMismatchItem, PostFinishAction, WorkerEvent};
        use std::sync::mpsc;

        let ctx = egui::Context::default();
        let mut state = StudioState::default();

        // 1. Worker disconnects without Finished (simulated thread panic) -> UI recovers
        let (tx, rx) = mpsc::channel::<WorkerEvent>();
        state.attach_test_worker_rx(rx);
        drop(tx);
        state.poll_worker(&ctx);
        assert!(!state.is_busy);
        assert!(state.logs.iter().any(|l| l.level == LogLevel::Error));

        // 2. Split-frame events followed by Finished with atomic PostFinishAction -> never dropped
        let (tx2, rx2) = mpsc::channel::<WorkerEvent>();
        state.attach_test_worker_rx(rx2);
        tx2.send(WorkerEvent::Log(LogLevel::Info, "Frame 1".to_string()))
            .unwrap();
        state.poll_worker(&ctx);
        assert!(state.is_busy);

        tx2.send(WorkerEvent::Finished {
            summary: "Validasi selesai".to_string(),
            ok: true,
            post_action: PostFinishAction::BatchValidationReady {
                files: vec![PathBuf::from("a.gmd")],
                mismatches: vec![BatchMismatchItem {
                    file_name: "a.gmd".to_string(),
                    valid_pointers: 5,
                    text_count: 4,
                }],
            },
        })
        .unwrap();
        state.poll_worker(&ctx);
        assert!(!state.is_busy);
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::BatchRebuild { .. })
        ));
    }

    #[test]
    fn close_active_file_clears_explorer_dirty_flag() {
        let mut state = sample_loaded_state();
        assert!(state.project_files.iter().any(|f| f.dirty));

        state.close_active_file();
        assert!(state.active_gmd.is_none());
        assert!(state.rows.is_empty());
        assert!(state.project_files.iter().all(|f| !f.dirty));
    }

    #[test]
    fn find_replace_works_accurately() {
        let mut state = sample_loaded_state();
        state.rows[1].target = "Gunakan Herbal Hijau.[BR]Sekarang!".to_string();
        state.recompute_all_qa();

        // Case-insensitive Find & Replace across active file
        state.fr_find = "herbal".to_string();
        state.fr_replace = "Ramuan".to_string();
        state.fr_case_sensitive = false;
        assert_eq!(state.find_replace_match_summary(), (1, 1));

        let (count, rows_hit) = state.replace_all_in_active_file();
        assert_eq!((count, rows_hit), (1, 1));
        assert_eq!(state.rows[1].target, "Gunakan Ramuan Hijau.[BR]Sekarang!");
    }

    #[test]
    fn unsaved_guard_and_batch_extract_require_confirmation() {
        let ctx = egui::Context::default();
        let mut state = sample_loaded_state();
        assert!(state.active_is_dirty());

        // Closing dirty file must ask confirmation instead of wiping edits
        state.request_close_active_file();
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::CloseActive
            })
        ));
        assert!(!state.rows.is_empty());

        // Opening another file while dirty must also ask confirmation
        state.pending_confirmation = None;
        state.request_open_gmd(ctx.clone(), PathBuf::from("other.gmd"), false);
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::OpenGmd { .. }
            })
        ));

        // Batch extract when active file is dirty (or .txt exists) must ask confirmation
        state.pending_confirmation = None;
        state.start_batch_extract(ctx);
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmBatchExtractOverwrite { .. })
        ));
    }

    #[test]
    fn find_replace_reveals_hidden_matches_and_handles_unicode_lowercase() {
        let mut state = sample_loaded_state();
        state.rows[0].target = "Ada di İSTANBUL".to_string();
        state.rows[1].target = "Teks kedua".to_string();
        state.recompute_all_qa();

        // Hide row 1 via table search_query, then Find Next for "kedua"
        state.search_query = "istanbul".to_string();
        state.selected_row = Some(0);
        state.fr_find = "kedua".to_string();
        state.fr_case_sensitive = false;
        assert!(state.find_next_in_target());
        assert_eq!(state.selected_row, Some(1));
        state.ensure_row_cache();
        assert!(state.cached_filtered().contains(&1));

        // Replace when active row (1) doesn't match "İ" should jump to row 0
        state.fr_find = "İ".to_string();
        state.fr_replace = "I".to_string();
        assert_eq!(state.replace_in_selected_row(), 0);
        assert_eq!(state.selected_row, Some(0));

        // Now active row (0) matches multi-char lowercase 'İ' -> replaces cleanly
        assert_eq!(state.replace_in_selected_row(), 1);
        assert_eq!(state.rows[0].target, "Ada di ISTANBUL");
    }

    #[test]
    fn subfolder_confirmed_keys_disambiguate_same_filename() {
        let mut state = StudioState::default();
        state.project_folder = Some(PathBuf::from("C:/re6/loc"));
        let k1 = state.confirmed_file_key(std::path::Path::new("C:/re6/loc/ch1/msg.gmd"));
        let k2 = state.confirmed_file_key(std::path::Path::new("C:/re6/loc/ch2/msg.gmd"));
        assert_eq!(k1, "ch1/msg.gmd");
        assert_eq!(k2, "ch2/msg.gmd");
        assert_ne!(k1, k2);
    }

    #[test]
    fn exit_and_restore_require_confirmation_and_revert_syncs_confirmed_map() {
        let ctx = egui::Context::default();
        let mut state = sample_loaded_state();
        assert!(state.active_is_dirty());

        // Exit while dirty must ask confirmation instead of closing immediately
        state.request_exit_app(&ctx);
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::ExitApp
            })
        ));
        assert!(!state.allow_exit_without_prompt);

        // Restore backup must ask confirmation instead of overwriting immediately
        state.pending_confirmation = None;
        state.start_restore_active_backup(ctx);
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmRestoreBackup { .. })
        ));

        // Reverting a confirmed row must remove it from confirmed_by_file
        state.selected_row = Some(0);
        state.rows[0].confirmed = true;
        state.record_active_confirmed();
        let key = state.confirmed_file_key(state.active_gmd.as_deref().unwrap());
        assert!(state
            .confirmed_by_file
            .get(&key)
            .is_some_and(|v| v.contains(&0)));

        state.revert_selected_row();
        assert!(!state.rows[0].confirmed);
        assert!(!state
            .confirmed_by_file
            .get(&key)
            .is_some_and(|v| v.contains(&0)));

        // Cached Find & Replace summary invalidates immediately when rows change
        state.fr_find = "Herbal".to_string();
        state.fr_case_sensitive = false;
        assert_eq!(state.find_replace_match_summary(), (1, 1));
        state.rows[1].target = "Tanpa kecocokan".to_string();
        state.recompute_row_qa(1);
        assert_eq!(state.find_replace_match_summary(), (0, 0));
    }

    #[test]
    fn save_project_gmd_as_enforces_gmd_extension_and_writes_valid_binary() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("re6_save_gmd_test_{unique}"));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Build minimal valid 1-pointer GMD on disk
        let mut raw = Vec::new();
        raw.extend_from_slice(b"GMD\0\x02\x00\x01\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08");
        raw.extend_from_slice(&1u32.to_le_bytes()); // total_pointers = 1
        raw.extend_from_slice(&0u32.to_le_bytes()); // ptr 0 = offset 0
        raw.extend_from_slice(&6u32.to_le_bytes()); // text_block_size = 6 ("Hello\0")
        raw.extend_from_slice(b"Hello\0");

        let src_gmd = temp_dir.join("orig.gmd");
        std::fs::write(&src_gmd, &raw).unwrap();

        let mut state = StudioState::default();
        assert_eq!(state.ui_lang, UiLang::En); // English default
        state.active_gmd = Some(src_gmd);
        state.rows = vec![TranslationRow {
            index: 0,
            pointer_index: 0,
            relative_offset: 0,
            absolute_offset: 32,
            raw_status: EntryStatus::Ok,
            source: "Hello".to_string(),
            target: "Halo Dunia".to_string(),
            saved_target: "Hello".to_string(),
            confirmed: true,
            issues: Vec::new(),
        }];

        // Passing a path without .gmd extension must still save with .gmd extension
        let out_base = temp_dir.join("localized_copy");
        assert!(state.save_project_gmd_as(out_base));
        let out_gmd = temp_dir.join("localized_copy.gmd");
        assert!(out_gmd.exists());

        let reloaded = crate::gmd_core::load_gmd_file(&out_gmd).unwrap();
        assert_eq!(reloaded.entries.len(), 1);
        assert_eq!(reloaded.entries[0].text, "Halo Dunia");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn quick_tag_insert_replaces_selected_range_and_stats_compute_delta() {
        let mut s = "Halo | Dunia".to_string();
        // Replace " | " (chars 4..7) with "[BR]"
        let next_pos = inspector::insert_token_replacing_range(&mut s, 4, 7, "[BR]");
        assert_eq!(s, "Halo[BR]Dunia");
        assert_eq!(next_pos, 8);

        // Stats exclude [BR] from visible chars and count lines as [BR] + 1
        assert_eq!(inspector::dialogue_stats("Hello[BR]World"), (10, 2));
        assert_eq!(inspector::dialogue_stats(""), (0, 0));
        assert_eq!(inspector::format_length_delta(10, 10), "Δ 0");
        assert_eq!(inspector::format_length_delta(10, 15), "Δ +5 (+50%)");
        assert_eq!(inspector::format_length_delta(10, 8), "Δ -2 (-20%)");
    }

    #[test]
    fn jump_next_warning_cycles_to_qa_issue_rows() {
        let mut state = sample_loaded_state();
        state.selected_row = Some(0);
        state.jump_next_warning(state.selected_row);
        assert_eq!(state.selected_row, Some(1));
        state.jump_next_warning(state.selected_row);
        assert_eq!(state.selected_row, Some(2));
    }

    #[test]
    fn batch_rebuild_and_txt_rebuild_guard_unsaved_edits() {
        let ctx = egui::Context::default();
        let mut state = sample_loaded_state();
        assert!(state.active_is_dirty());

        // TXT -> Rebuild... while dirty must ask confirmation instead of wiping edits
        state.request_rebuild_from_txt_file(ctx.clone(), PathBuf::from("external.txt"));
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::RebuildFromTxt(_)
            })
        ));

        // Batch Rebuild while dirty must also ask confirmation
        state.pending_confirmation = None;
        state.request_batch_rebuild(ctx);
        assert!(matches!(
            state.pending_confirmation,
            Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::BatchRebuild
            })
        ));
    }

    #[test]
    fn project_scanned_refreshes_active_disk_flags_and_sync_save_validates_pointer_count() {
        use crate::state::{PostFinishAction, ProjectFileEntry, WorkerEvent};
        use std::sync::mpsc;

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("re6_scan_flag_test_{unique}"));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let mut raw = Vec::new();
        raw.extend_from_slice(b"GMD\0\x02\x00\x01\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08");
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&0u32.to_le_bytes());
        raw.extend_from_slice(&6u32.to_le_bytes());
        raw.extend_from_slice(b"Hello\0");

        let gmd_path = temp_dir.join("msg.gmd");
        let txt_path = temp_dir.join("msg.txt");
        std::fs::write(&gmd_path, &raw).unwrap();

        let ctx = egui::Context::default();
        let mut state = sample_loaded_state();
        state.active_gmd = Some(gmd_path.clone());
        state.active_has_txt_cached = false;

        // Simulate Extract All creating msg.txt on disk then finishing ProjectScanned
        std::fs::write(&txt_path, "Hello[END]\n").unwrap();
        let (tx, rx) = mpsc::channel::<WorkerEvent>();
        state.attach_test_worker_rx(rx);
        tx.send(WorkerEvent::ProjectScanned {
            folder: temp_dir.clone(),
            files: vec![ProjectFileEntry {
                path: gmd_path.clone(),
                display_name: "msg.gmd".to_string(),
                total_entries: 1,
                translated_entries: 0,
                has_txt: true,
                has_bak: false,
                dirty: false,
                warning_count: 0,
            }],
        })
        .unwrap();
        tx.send(WorkerEvent::Finished {
            summary: "1 file".to_string(),
            ok: true,
            post_action: PostFinishAction::ProjectScanned,
        })
        .unwrap();
        state.poll_worker(&ctx);
        assert!(state.active_has_txt_cached);
        assert!(state.project_files.iter().any(|f| f.path == gmd_path && f.has_txt));

        // save_project_gmd_sync must reject mismatched row count (4 rows vs 1 valid pointer on disk)
        assert!(!state.save_project_gmd_sync());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
