use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::i18n::{t, UiLang};
use crate::state::{file_name_display, StudioState, WorkspaceMode};
use crate::theme::{StudioPalette, ACTION_BAR_HEIGHT, MENU_BAR_HEIGHT, SPACE_XS};

const TOOLBAR_CONTROL_HEIGHT: f32 = 28.0;
const TOOLBAR_RADIUS: u8 = 4;

/// Renders the RE6 Localization Tool desktop Menu Bar (`File`, `Open`, `Edit`,
/// `Import & Export`, `View`, `Log`, `About`) and grouped 40px action toolbar
/// (File/Patch vs Edit/QA vs Right utility toggles).
pub fn render_top_bar(ctx: &egui::Context, state: &mut StudioState, palette: &StudioPalette) {
    let lang = state.ui_lang;

    // 1. Desktop Menu Bar (28px, strictly single-row, bottom 1px hairline)
    egui::TopBottomPanel::top("studio_menu_navbar")
        .exact_height(MENU_BAR_HEIGHT)
        .show_separator_line(true)
        .frame(
            egui::Frame::NONE
                .fill(palette.bg_canvas)
                .inner_margin(egui::Margin::symmetric(12, 2)),
        )
        .show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);

                let has_file = state.active_gmd.is_some();
                let has_rows = !state.rows.is_empty();
                let has_selected = state.selected_row.is_some();
                let has_project_files = !state.project_files.is_empty();
                let editable = has_rows && !state.is_busy;

                // FILE (.GMD-only Save Project)
                ui.menu_button(t(lang, "File", "Berkas"), |ui| {
                    prepare_dropdown_menu(ui, 260.0);
                    if menu_action(
                        ui,
                        has_file && !state.is_busy,
                        t(lang, "Save Project (.GMD)", "Simpan Proyek (.GMD)"),
                        "Ctrl+S",
                    ) {
                        ui.close_menu();
                        state.request_rebuild_active(ctx.clone());
                    }
                    if menu_action(
                        ui,
                        has_file && !state.is_busy,
                        t(lang, "Save Project As (.GMD)...", "Simpan Proyek Sebagai (.GMD)..."),
                        "",
                    ) {
                        ui.close_menu();
                        let default_name = state
                            .active_gmd
                            .as_deref()
                            .map(file_name_display)
                            .unwrap_or_else(|| "localized.gmd".to_string());
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name(&default_name)
                            .add_filter("RE6 GMD File", &["gmd"])
                            .save_file()
                        {
                            state.save_project_gmd_as(p);
                        }
                    }
                    if state.active_has_bak() {
                        ui.separator();
                        if menu_action(
                            ui,
                            !state.is_busy,
                            t(lang, "Restore Backup (.gmd.bak)", "Pulihkan Backup (.gmd.bak)"),
                            "",
                        ) {
                            ui.close_menu();
                            state.start_restore_active_backup(ctx.clone());
                        }
                    }
                    if has_file || state.project_folder.is_some() {
                        ui.separator();
                        if menu_action(
                            ui,
                            true,
                            t(lang, "Open Containing Folder", "Buka Folder File"),
                            "",
                        ) {
                            ui.close_menu();
                            state.open_workspace_folder();
                        }
                    }
                    if has_file
                        && menu_action(
                            ui,
                            !state.is_busy,
                            t(lang, "Close Active File", "Tutup File Aktif"),
                            "",
                        )
                    {
                        ui.close_menu();
                        state.request_close_active_file();
                    }
                    ui.separator();
                    if menu_action(ui, true, t(lang, "Exit", "Keluar"), "Alt+F4") {
                        ui.close_menu();
                        state.request_exit_app(ctx);
                    }
                });

                // OPEN (Files & project folders)
                ui.menu_button(t(lang, "Open", "Buka"), |ui| {
                    prepare_dropdown_menu(ui, 230.0);
                    if menu_action(
                        ui,
                        !state.is_busy,
                        t(lang, "Open .GMD File...", "Buka File .GMD..."),
                        "",
                    ) {
                        ui.close_menu();
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("RE6 GMD File", &["gmd"])
                            .pick_file()
                        {
                            state.request_open_gmd(ctx.clone(), path, true);
                        }
                    }
                    if menu_action(
                        ui,
                        !state.is_busy,
                        t(lang, "Open Project Folder...", "Buka Folder Proyek..."),
                        "",
                    ) {
                        ui.close_menu();
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            state.workspace_mode = WorkspaceMode::Batch;
                            state.start_scan_project_folder(ctx.clone(), folder);
                        }
                    }
                    if let Some(folder) = state.project_folder.clone() {
                        ui.separator();
                        if menu_action(
                            ui,
                            !state.is_busy,
                            t(lang, "Refresh Project Folder", "Segarkan Folder Proyek"),
                            "",
                        ) {
                            ui.close_menu();
                            state.start_scan_project_folder(ctx.clone(), folder);
                        }
                    }
                });

                // EDIT (Core editing actions only)
                ui.menu_button(t(lang, "Edit", "Edit"), |ui| {
                    prepare_dropdown_menu(ui, 265.0);
                    if menu_action(
                        ui,
                        editable,
                        t(lang, "Find & Replace...", "Cari & Ganti..."),
                        "Ctrl+H",
                    ) {
                        ui.close_menu();
                        state.show_find_replace_modal = true;
                    }
                    ui.separator();
                    if menu_action(
                        ui,
                        editable && has_selected,
                        t(lang, "Copy Source to Target", "Salin Source ke Target"),
                        "",
                    ) {
                        ui.close_menu();
                        state.copy_source_to_target_selected();
                    }
                    if menu_action(
                        ui,
                        editable && has_selected,
                        t(lang, "Revert Active Row", "Kembalikan Baris Aktif"),
                        "Alt+R",
                    ) {
                        ui.close_menu();
                        state.revert_selected_row();
                    }
                    ui.separator();
                    if menu_action(
                        ui,
                        editable,
                        t(lang, "Confirm & Next Untranslated", "Konfirmasi & Baris Berikutnya"),
                        "Ctrl+Enter",
                    ) {
                        ui.close_menu();
                        state.show_inspector = true;
                        state.confirm_and_jump_next_untranslated();
                    }
                });

                // IMPORT & EXPORT (Compact narrow dropdown; format hints in tooltips)
                ui.menu_button(t(lang, "Import & Export", "Impor & Ekspor"), |ui| {
                    prepare_dropdown_menu(ui, 165.0);
                    menu_section_header(ui, "TXT", palette);
                    if menu_action_tip(
                        ui,
                        has_file && !state.is_busy,
                        t(lang, "Extract", "Ekstrak"),
                        t(
                            lang,
                            "Extract active .gmd into companion .txt (.GMD -> .TXT)",
                            "Ekstrak .gmd aktif ke file .txt pendamping (.GMD -> .TXT)",
                        ),
                    ) {
                        ui.close_menu();
                        state.start_extract_active(ctx.clone());
                    }
                    if menu_action_tip(
                        ui,
                        editable,
                        t(lang, "Export...", "Ekspor..."),
                        t(
                            lang,
                            "Export Target column to a .txt file",
                            "Ekspor kolom Target ke file .txt",
                        ),
                    ) {
                        ui.close_menu();
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Text File", &["txt"])
                            .save_file()
                        {
                            state.export_target_to_txt(Some(p));
                        }
                    }
                    if menu_action_tip(
                        ui,
                        editable,
                        t(lang, "Import...", "Impor..."),
                        t(
                            lang,
                            "Import lines from a .txt file into Target column",
                            "Impor baris dari file .txt ke kolom Target",
                        ),
                    ) {
                        ui.close_menu();
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Text File", &["txt"])
                            .pick_file()
                        {
                            state.import_txt_into_targets(&p);
                        }
                    }
                    if menu_action_tip(
                        ui,
                        has_file && !state.is_busy,
                        "Rebuild...",
                        t(
                            lang,
                            "Rebuild active .gmd directly from a .txt file (.TXT -> .GMD)",
                            "Rebuild .gmd aktif langsung dari file .txt (.TXT -> .GMD)",
                        ),
                    ) {
                        ui.close_menu();
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Text File", &["txt"])
                            .pick_file()
                        {
                            state.request_rebuild_from_txt_file(ctx.clone(), p);
                        }
                    }

                    ui.separator();
                    menu_section_header(ui, "CSV", palette);
                    if menu_action_tip(
                        ui,
                        editable,
                        t(lang, "Export...", "Ekspor..."),
                        t(
                            lang,
                            "Export bilingual Source/Target table to .csv",
                            "Ekspor tabel Source/Target bilingual ke .csv",
                        ),
                    ) {
                        ui.close_menu();
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("CSV File", &["csv"])
                            .save_file()
                        {
                            state.export_bilingual_csv_file(&p);
                        }
                    }
                    if menu_action_tip(
                        ui,
                        editable,
                        t(lang, "Import...", "Impor..."),
                        t(
                            lang,
                            "Import translated Targets from a bilingual .csv",
                            "Impor kolom Target dari file .csv bilingual",
                        ),
                    ) {
                        ui.close_menu();
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("CSV File", &["csv"])
                            .pick_file()
                        {
                            state.import_bilingual_csv_file(&p);
                        }
                    }

                    if has_project_files {
                        ui.separator();
                        menu_section_header(ui, "BATCH", palette);
                        if menu_action_tip(
                            ui,
                            !state.is_busy,
                            t(lang, "Extract All", "Ekstrak Semua"),
                            t(
                                lang,
                                "Extract all .gmd files in Project Explorer to .txt (.GMD -> .TXT)",
                                "Ekstrak semua file .gmd di Project Explorer ke .txt (.GMD -> .TXT)",
                            ),
                        ) {
                            ui.close_menu();
                            state.start_batch_extract(ctx.clone());
                        }
                        if menu_action_tip(
                            ui,
                            !state.is_busy,
                            t(lang, "Rebuild All", "Rebuild Semua"),
                            t(
                                lang,
                                "Rebuild all .gmd files that have a companion .txt (.TXT -> .GMD)",
                                "Rebuild semua file .gmd yang memiliki pasangan .txt (.TXT -> .GMD)",
                            ),
                        ) {
                            ui.close_menu();
                            state.request_batch_rebuild(ctx.clone());
                        }
                        if state.project_files.iter().any(|f| f.has_bak)
                            && menu_action_tip(
                                ui,
                                !state.is_busy,
                                t(lang, "Restore Backups", "Pulihkan Backup"),
                                t(
                                    lang,
                                    "Restore all .gmd files from their .gmd.bak backups",
                                    "Pulihkan semua file .gmd dari salinan .gmd.bak",
                                ),
                            )
                        {
                            ui.close_menu();
                            state.start_batch_restore(ctx.clone());
                        }
                    }
                });

                // VIEW (Panel visibility & UI Language)
                ui.menu_button(t(lang, "View", "Tampilan"), |ui| {
                    prepare_dropdown_menu(ui, 240.0);
                    menu_section_header(ui, t(lang, "PANELS", "PANEL"), palette);
                    let exp_label = if state.show_explorer {
                        t(lang, "Hide Project Explorer", "Sembunyikan Project Explorer")
                    } else {
                        t(lang, "Show Project Explorer", "Tampilkan Project Explorer")
                    };
                    if menu_action(ui, true, exp_label, "Ctrl+\\") {
                        ui.close_menu();
                        state.show_explorer = !state.show_explorer;
                    }
                    let insp_label = if state.show_inspector {
                        t(lang, "Hide Inspector Panel", "Sembunyikan Panel Inspector")
                    } else {
                        t(lang, "Show Inspector Panel", "Tampilkan Panel Inspector")
                    };
                    if menu_action(ui, true, insp_label, "") {
                        ui.close_menu();
                        state.show_inspector = !state.show_inspector;
                    }
                    ui.separator();
                    menu_section_header(
                        ui,
                        t(lang, "UI LANGUAGE", "BAHASA ANTARMUKA"),
                        palette,
                    );
                    for choice in [UiLang::En, UiLang::Id] {
                        let marker = if state.ui_lang == choice {
                            format!("[x] {}", choice.display_name())
                        } else {
                            format!("[ ] {}", choice.display_name())
                        };
                        if menu_action(ui, true, &marker, "") {
                            state.ui_lang = choice;
                            ui.close_menu();
                        }
                    }
                });

                // LOG
                ui.menu_button(t(lang, "Log", "Log"), |ui| {
                    prepare_dropdown_menu(ui, 220.0);
                    let toggle_txt = if state.show_log_drawer {
                        t(lang, "Hide Log Drawer", "Sembunyikan Panel Log")
                    } else {
                        t(lang, "Show Log Drawer", "Tampilkan Panel Log")
                    };
                    if menu_action(ui, true, toggle_txt, "Ctrl+L") {
                        ui.close_menu();
                        state.toggle_log_drawer();
                    }
                    ui.checkbox(
                        &mut state.auto_scroll_log,
                        t(lang, "Auto-scroll Logs", "Gulir Otomatis Log"),
                    );
                    ui.separator();
                    if menu_action(ui, true, t(lang, "Copy All Logs", "Salin Semua Log"), "") {
                        ui.close_menu();
                        ctx.copy_text(state.format_logs_dump());
                    }
                    if menu_action(ui, true, t(lang, "Clear Logs", "Bersihkan Log"), "") {
                        ui.close_menu();
                        state.logs.clear();
                    }
                });

                // ABOUT
                ui.menu_button(t(lang, "About", "Tentang"), |ui| {
                    prepare_dropdown_menu(ui, 235.0);
                    if menu_action(
                        ui,
                        true,
                        t(lang, "Keyboard Shortcuts...", "Pintasan Keyboard..."),
                        "",
                    ) {
                        ui.close_menu();
                        state.show_shortcuts_modal = true;
                    }
                    if menu_action(
                        ui,
                        true,
                        t(
                            lang,
                            "About RE6 Localization Tool...",
                            "Tentang RE6 Localization Tool...",
                        ),
                        "",
                    ) {
                        ui.close_menu();
                        state.show_about_modal = true;
                    }
                });

                // Right-aligned active document indicator
                if let Some(active) = state.active_gmd.as_deref() {
                    if ui.available_width() > 140.0 {
                        let dirty = state.active_is_dirty();
                        let name = file_name_display(active);
                        let label = if dirty { format!("{name} *") } else { name };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(label)
                                        .small()
                                        .monospace()
                                        .color(if dirty {
                                            palette.warning
                                        } else {
                                            palette.text_muted
                                        }),
                                )
                                .truncate(),
                            )
                            .on_hover_text(active.display().to_string());
                        });
                    }
                }
            });
        });

    // 2. Grouped Action Toolbar (40px, 4px grid: Workspace | File/Patch | Edit/QA | Right utilities)
    let qa_warnings = if !state.rows.is_empty() {
        state.row_metrics().warnings
    } else {
        0
    };

    egui::TopBottomPanel::top("studio_action_bar")
        .exact_height(ACTION_BAR_HEIGHT)
        .show_separator_line(true)
        .frame(
            egui::Frame::NONE
                .fill(palette.bg_surface)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            let compact = ui.available_width() < 1080.0;
            let mut show_inspector = state.show_inspector;
            let mut create_backup = state.create_backup;

            egui::Sides::new()
                .spacing(12.0)
                .height(TOOLBAR_CONTROL_HEIGHT)
                .show(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);

                        // Workspace & Mode group
                        let exp_btn = toggle_toolbar_button(
                            "Explorer",
                            state.show_explorer,
                            palette.accent,
                            palette,
                        );
                        if ui
                            .add(exp_btn)
                            .on_hover_text(t(
                                lang,
                                "Toggle Project Explorer (Ctrl+\\)",
                                "Tampilkan/Sembunyikan Project Explorer (Ctrl+\\)",
                            ))
                            .clicked()
                        {
                            state.show_explorer = !state.show_explorer;
                        }

                        egui::Frame::NONE
                            .fill(palette.bg_canvas)
                            .stroke(Stroke::new(1.0_f32, palette.border_subtle))
                            .corner_radius(CornerRadius::same(TOOLBAR_RADIUS))
                            .inner_margin(egui::Margin::same(2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    ui.spacing_mut().button_padding = egui::vec2(8.0, 2.0);
                                    for (mode, label) in [
                                        (WorkspaceMode::Single, t(lang, "Single", "Tunggal")),
                                        (WorkspaceMode::Batch, "Batch"),
                                    ] {
                                        let active = state.workspace_mode == mode;
                                        let seg = egui::Button::new(
                                            RichText::new(label)
                                                .small()
                                                .color(if active {
                                                    palette.text_primary
                                                } else {
                                                    palette.text_muted
                                                }),
                                        )
                                        .fill(if active {
                                            palette.bg_elevated
                                        } else {
                                            egui::Color32::TRANSPARENT
                                        })
                                        .stroke(if active {
                                            Stroke::new(1.0_f32, palette.border_strong)
                                        } else {
                                            Stroke::NONE
                                        })
                                        .corner_radius(CornerRadius::same(3))
                                        .min_size(Vec2::new(0.0, TOOLBAR_CONTROL_HEIGHT - 4.0));
                                        if ui.add(seg).clicked() {
                                            state.workspace_mode = mode;
                                        }
                                    }
                                });
                            });

                        // FILE / PATCH GROUP
                        match state.workspace_mode {
                            WorkspaceMode::Single => {
                                if state.active_gmd.is_some() {
                                    paint_toolbar_divider(ui, palette.border_subtle);
                                    if !compact {
                                        toolbar_group_tag(
                                            ui,
                                            t(lang, "PATCH", "PATCH"),
                                            palette,
                                        );
                                    }

                                    if ui
                                        .add_enabled(
                                            !state.is_busy,
                                            secondary_toolbar_button(
                                                t(lang, "Extract", "Ekstrak"),
                                                palette,
                                            ),
                                        )
                                        .on_hover_text(t(
                                            lang,
                                            "Extract active .gmd to .txt",
                                            "Ekstrak file .gmd aktif ke .txt",
                                        ))
                                        .clicked()
                                    {
                                        state.start_extract_active(ctx.clone());
                                    }

                                    let dirty = state.active_is_dirty();
                                    let save_label = if dirty {
                                        t(lang, "Save .GMD *", "Simpan .GMD *")
                                    } else {
                                        t(lang, "Save .GMD", "Simpan .GMD")
                                    };
                                    if ui
                                        .add_enabled(
                                            !state.is_busy,
                                            primary_toolbar_button(save_label, palette),
                                        )
                                        .on_hover_text(t(
                                            lang,
                                            "Validate pointers & save changes to .gmd (Ctrl+S)",
                                            "Validasi pointer & simpan perubahan ke .gmd (Ctrl+S)",
                                        ))
                                        .clicked()
                                    {
                                        state.request_rebuild_active(ctx.clone());
                                    }
                                }
                            }
                            WorkspaceMode::Batch => {
                                if !state.project_files.is_empty() {
                                    paint_toolbar_divider(ui, palette.border_subtle);
                                    if !compact {
                                        toolbar_group_tag(ui, "PATCH", palette);
                                    }

                                    if ui
                                        .add_enabled(
                                            !state.is_busy,
                                            secondary_toolbar_button(
                                                t(lang, "Extract All", "Ekstrak Semua"),
                                                palette,
                                            ),
                                        )
                                        .clicked()
                                    {
                                        state.start_batch_extract(ctx.clone());
                                    }

                                    if ui
                                        .add_enabled(
                                            !state.is_busy,
                                            primary_toolbar_button(
                                                t(lang, "Rebuild All", "Rebuild Semua"),
                                                palette,
                                            ),
                                        )
                                        .clicked()
                                    {
                                        state.request_batch_rebuild(ctx.clone());
                                    }
                                }
                            }
                        }

                        // EDIT / QA GROUP (shown whenever a file is open in table)
                        if !state.rows.is_empty() {
                            paint_toolbar_divider(ui, palette.border_subtle);
                            if !compact {
                                toolbar_group_tag(ui, "EDIT / QA", palette);
                            }

                            let fr_label = if compact {
                                t(lang, "Replace", "Ganti")
                            } else {
                                t(lang, "Find & Replace", "Cari & Ganti")
                            };
                            if ui
                                .add_enabled(
                                    !state.is_busy,
                                    secondary_toolbar_button(fr_label, palette),
                                )
                                .on_hover_text(t(
                                    lang,
                                    "Find & replace text in Target column (Ctrl+H)",
                                    "Cari & ganti teks di kolom Target (Ctrl+H)",
                                ))
                                .clicked()
                            {
                                state.show_find_replace_modal = true;
                            }

                            if qa_warnings > 0 {
                                let qa_label = format!("Next QA ({qa_warnings})");
                                let qa_btn = egui::Button::new(
                                    RichText::new(qa_label)
                                        .small()
                                        .strong()
                                        .monospace()
                                        .color(palette.warning),
                                )
                                .fill(palette.warning_bg)
                                .stroke(Stroke::new(1.0_f32, palette.warning))
                                .corner_radius(CornerRadius::same(TOOLBAR_RADIUS))
                                .min_size(Vec2::new(0.0, TOOLBAR_CONTROL_HEIGHT));
                                if ui
                                    .add(qa_btn)
                                    .on_hover_text(t(
                                        lang,
                                        "Jump to the next row with a QA warning or tag mismatch",
                                        "Lompat ke baris berikutnya yang memiliki warning QA atau ketidakcocokan tag",
                                    ))
                                    .clicked()
                                {
                                    let cur = state.selected_row;
                                    state.jump_next_warning(cur);
                                }
                            }
                        }
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.spacing_mut().button_padding = egui::vec2(9.0, 4.0);

                        let insp_btn = toggle_toolbar_button(
                            "Inspector",
                            show_inspector,
                            palette.accent,
                            palette,
                        );
                        if ui
                            .add(insp_btn)
                            .on_hover_text(t(
                                lang,
                                "Show or hide right Inspector panel",
                                "Tampilkan atau sembunyikan panel Inspector kanan",
                            ))
                            .clicked()
                        {
                            show_inspector = !show_inspector;
                        }

                        paint_toolbar_divider(ui, palette.border_subtle);

                        let bak_label = if create_backup {
                            t(lang, "Backup .bak: On", "Backup .bak: Aktif")
                        } else {
                            t(lang, "Backup .bak: Off", "Backup .bak: Mati")
                        };
                        let bak_short = if create_backup { "Bak: On" } else { "Bak: Off" };
                        let bak_btn = toggle_toolbar_button(
                            if compact { bak_short } else { bak_label },
                            create_backup,
                            palette.ok,
                            palette,
                        );
                        if ui
                            .add(bak_btn)
                            .on_hover_text(t(
                                lang,
                                "Preserve original .gmd.bak copy before saving",
                                "Pertahankan salinan asli .gmd.bak sebelum menyimpan",
                            ))
                            .clicked()
                        {
                            create_backup = !create_backup;
                        }
                    },
                );

            state.show_inspector = show_inspector;
            state.create_backup = create_backup;
        });
}

fn toolbar_group_tag(ui: &mut egui::Ui, label: &str, palette: &StudioPalette) {
    ui.add_space(SPACE_XS * 0.5);
    ui.label(
        RichText::new(label)
            .size(10.0)
            .strong()
            .monospace()
            .color(palette.text_muted),
    );
}

fn prepare_dropdown_menu(ui: &mut egui::Ui, min_width: f32) {
    ui.set_min_width(min_width);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = Stroke::NONE;
    widgets.hovered.bg_stroke = Stroke::NONE;
    widgets.active.bg_stroke = Stroke::NONE;
}

fn menu_section_header(ui: &mut egui::Ui, title: &str, palette: &StudioPalette) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(title)
            .size(10.5)
            .strong()
            .color(palette.text_muted),
    );
    ui.add_space(2.0);
}

fn menu_action(ui: &mut egui::Ui, enabled: bool, label: &str, shortcut: &str) -> bool {
    let mut btn = egui::Button::new(RichText::new(label).size(12.5))
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(ui.available_width(), 26.0));
    if !shortcut.is_empty() {
        btn = btn.shortcut_text(RichText::new(shortcut).small().monospace());
    }
    ui.add_enabled(enabled, btn).clicked()
}

fn menu_action_tip(ui: &mut egui::Ui, enabled: bool, label: &str, tooltip: &str) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(12.5))
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(ui.available_width(), 26.0));
    ui.add_enabled(enabled, btn).on_hover_text(tooltip).clicked()
}

fn primary_toolbar_button<'a>(label: &'a str, palette: &StudioPalette) -> egui::Button<'a> {
    egui::Button::new(
        RichText::new(label)
            .small()
            .strong()
            .color(palette.btn_primary_fg),
    )
    .fill(palette.btn_primary_bg)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(TOOLBAR_RADIUS))
    .min_size(Vec2::new(0.0, TOOLBAR_CONTROL_HEIGHT))
}

fn secondary_toolbar_button<'a>(label: &'a str, palette: &StudioPalette) -> egui::Button<'a> {
    egui::Button::new(RichText::new(label).small().color(palette.text_primary))
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(CornerRadius::same(TOOLBAR_RADIUS))
        .min_size(Vec2::new(0.0, TOOLBAR_CONTROL_HEIGHT))
}

fn toggle_toolbar_button<'a>(
    label: &'a str,
    active: bool,
    active_border: egui::Color32,
    palette: &StudioPalette,
) -> egui::Button<'a> {
    egui::Button::new(
        RichText::new(label)
            .small()
            .strong()
            .color(if active {
                palette.text_primary
            } else {
                palette.text_muted
            }),
    )
    .fill(if active {
        palette.bg_elevated
    } else {
        egui::Color32::TRANSPARENT
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active {
            active_border
        } else {
            palette.border_subtle
        },
    ))
    .corner_radius(CornerRadius::same(TOOLBAR_RADIUS))
    .min_size(Vec2::new(0.0, TOOLBAR_CONTROL_HEIGHT))
}

fn paint_toolbar_divider(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(6.0, TOOLBAR_CONTROL_HEIGHT), egui::Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.center().x, rect.min.y + 5.0),
            egui::pos2(rect.center().x, rect.max.y - 5.0),
        ],
        Stroke::new(1.0_f32, color),
    );
}
