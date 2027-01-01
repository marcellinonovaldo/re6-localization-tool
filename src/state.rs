use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;

use crate::gmd_core::{
    self, backup_path_for, collect_gmd_files, default_txt_path, CoreLog, EntryStatus,
    GmdDocument, GmdError, GmdHeaderInfo, LogLevel, RebuildOptions,
};
use crate::i18n::UiLang;
use crate::qa::{self, evaluate_row_qa, max_severity, QaIssue, QaSeverity};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceMode {
    Single,
    Batch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowFilter {
    All,
    Untranslated,
    Edited,
    Warning,
}

#[derive(Debug, Clone)]
pub struct UiLogEntry {
    pub seq: usize,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct TranslationRow {
    pub index: usize,
    pub pointer_index: usize,
    pub relative_offset: u32,
    pub absolute_offset: usize,
    pub raw_status: EntryStatus,
    /// Original reference text (EN / original GMD). Locked in Inspector.
    pub source: String,
    /// Editable translation text (ID / modified GMD).
    pub target: String,
    /// Last persisted target text on disk (to track dirty/synced status).
    pub saved_target: String,
    /// Explicitly confirmed by translator (e.g. via Ctrl+Enter even when target == source).
    pub confirmed: bool,
    /// Cached inline QA findings for this row.
    pub issues: Vec<QaIssue>,
}

impl TranslationRow {
    pub fn is_empty_source(&self) -> bool {
        self.source.trim().is_empty()
    }

    pub fn is_translated(&self) -> bool {
        if self.is_empty_source() {
            return true;
        }
        self.confirmed || self.target != self.source
    }

    pub fn is_untranslated(&self) -> bool {
        !self.is_translated()
    }

    pub fn is_edited(&self) -> bool {
        self.target != self.source || self.target != self.saved_target || self.confirmed
    }

    pub fn is_dirty(&self) -> bool {
        self.target != self.saved_target
    }

    pub fn max_qa_severity(&self) -> Option<QaSeverity> {
        max_severity(&self.issues)
    }

    pub fn has_warning_or_error(&self) -> bool {
        !self.issues.is_empty()
    }

    pub fn recompute_qa(&mut self) {
        self.issues = evaluate_row_qa(
            &self.source,
            &self.target,
            self.raw_status,
            self.is_edited(),
        );
    }
}

#[derive(Debug, Clone)]
pub struct ProjectFileEntry {
    pub path: PathBuf,
    pub display_name: String,
    pub total_entries: usize,
    pub translated_entries: usize,
    pub has_txt: bool,
    pub has_bak: bool,
    pub dirty: bool,
    pub warning_count: usize,
}

impl ProjectFileEntry {
    pub fn progress_ratio(&self) -> f32 {
        if self.total_entries == 0 {
            0.0
        } else {
            (self.translated_entries as f32 / self.total_entries as f32).clamp(0.0, 1.0)
        }
    }

    pub fn progress_percent(&self) -> u32 {
        (self.progress_ratio() * 100.0).round() as u32
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowMetrics {
    pub untranslated: usize,
    pub edited: usize,
    pub warnings: usize,
    pub translated: usize,
    pub translatable: usize,
    pub dirty: bool,
}

#[derive(Debug, Clone)]
pub struct BatchMismatchItem {
    pub file_name: String,
    pub valid_pointers: usize,
    pub text_count: usize,
}

#[derive(Debug, Clone)]
pub enum DiscardTarget {
    OpenGmd {
        path: PathBuf,
        switch_to_single_mode: bool,
    },
    CloseActive,
    ExitApp,
    RebuildFromTxt(PathBuf),
    BatchRebuild,
}

#[derive(Debug, Clone)]
pub enum PendingAction {
    SingleRebuild {
        gmd_path: PathBuf,
        texts: Vec<String>,
        valid_pointers: usize,
        text_count: usize,
        source_label: String,
        sync_companion_txt: bool,
    },
    BatchRebuild {
        files: Vec<PathBuf>,
        mismatches: Vec<BatchMismatchItem>,
    },
    ConfirmExtractOverwrite {
        gmd_path: PathBuf,
        txt_path: PathBuf,
    },
    ConfirmBatchExtractOverwrite {
        files: Vec<PathBuf>,
        existing_txt_count: usize,
    },
    ConfirmRestoreBackup {
        gmd_path: PathBuf,
    },
    ConfirmBatchRestore {
        files: Vec<PathBuf>,
    },
    ConfirmDiscardUnsaved {
        target: DiscardTarget,
    },
}

#[derive(Debug)]
pub enum PostFinishAction {
    None,
    RefreshActiveFile {
        path: PathBuf,
        prefer_gmd_over_txt: bool,
    },
    RefreshProjectFolder {
        reload_active: bool,
        prefer_gmd_over_txt: bool,
    },
    ProjectScanned,
    BatchValidationReady {
        files: Vec<PathBuf>,
        mismatches: Vec<BatchMismatchItem>,
    },
}

pub enum WorkerEvent {
    Log(LogLevel, String),
    Progress {
        current: usize,
        total: usize,
        label: String,
    },
    DocumentLoaded {
        path: PathBuf,
        header: GmdHeaderInfo,
        rows: Vec<TranslationRow>,
        loaded_from_txt: bool,
        source_from_bak: bool,
    },
    ProjectScanned {
        folder: PathBuf,
        files: Vec<ProjectFileEntry>,
    },
    Finished {
        summary: String,
        ok: bool,
        post_action: PostFinishAction,
    },
}

pub struct StudioState {
    // UI language & layout preferences (Dark Mode only, Inspector fixed right)
    pub ui_lang: UiLang,
    pub workspace_mode: WorkspaceMode,
    pub show_explorer: bool,
    pub show_inspector: bool,
    pub show_log_drawer: bool,
    pub show_shortcuts_modal: bool,
    pub show_about_modal: bool,
    pub show_find_replace_modal: bool,

    // Session confirmed rows per file
    pub confirmed_by_file: BTreeMap<String, Vec<usize>>,

    // Find & Replace state + O(1) match summary cache
    pub fr_find: String,
    pub fr_replace: String,
    pub fr_case_sensitive: bool,
    fr_summary_cache_key: Option<(String, bool, u64)>,
    cached_fr_summary: (usize, usize),

    // Window close confirmation bypass flag (set only after user confirms exit)
    pub allow_exit_without_prompt: bool,

    // Safe rebuild & scan options
    pub create_backup: bool,
    pub batch_recursive: bool,
    pub auto_scroll_log: bool,

    // Project Explorer state
    pub project_folder: Option<PathBuf>,
    pub project_files: Vec<ProjectFileEntry>,
    pub explorer_filter: String,
    reload_active_after_scan: Option<bool>,

    // Active document state
    pub active_gmd: Option<PathBuf>,
    pub active_header: Option<GmdHeaderInfo>,
    pub rows: Vec<TranslationRow>,
    pub selected_row: Option<usize>,
    pub loaded_from_txt: bool,
    pub source_from_bak: bool,
    pub active_has_txt_cached: bool,
    pub active_has_bak_cached: bool,

    // Table search & filter + O(1) per-frame cache
    pub search_query: String,
    pub row_filter: RowFilter,
    rows_revision: u64,
    metrics_dirty: bool,
    filter_dirty: bool,
    cached_metrics: RowMetrics,
    cached_filtered: Vec<usize>,
    cached_filter_key: (String, RowFilter),

    // Keyboard & UI focus triggers
    pub focus_target_editor: bool,
    pub focus_search_box: bool,
    pub scroll_to_selected: bool,
    pub insert_br_trigger: bool,
    /// Optional tag token queued by a quick tag-insert button in Inspector.
    pub insert_tag_token: Option<String>,
    /// Tracks `(row_idx, sel_start_char, sel_end_char)` so clicking `+ [BR]` or a tag chip replaces selected text cleanly.
    pub last_editor_cursor: Option<(usize, usize, usize)>,

    // Modals
    pub pending_confirmation: Option<PendingAction>,

    // Background worker & progress
    pub is_busy: bool,
    worker_rx: Option<Receiver<WorkerEvent>>,
    pub progress_fraction: f32,
    pub progress_label: String,

    // Logs
    pub logs: Vec<UiLogEntry>,
    next_log_seq: usize,
    pub unread_warnings: usize,
    pub unread_errors: usize,
}

impl Default for StudioState {
    fn default() -> Self {
        let mut s = Self {
            ui_lang: UiLang::En,
            workspace_mode: WorkspaceMode::Single,
            show_explorer: true,
            show_inspector: true,
            show_log_drawer: false, // Hidden by default for maximum workspace
            show_shortcuts_modal: false,
            show_about_modal: false,
            show_find_replace_modal: false,
            confirmed_by_file: BTreeMap::new(),
            fr_find: String::new(),
            fr_replace: String::new(),
            fr_case_sensitive: false,
            fr_summary_cache_key: None,
            cached_fr_summary: (0, 0),
            allow_exit_without_prompt: false,
            create_backup: true,
            batch_recursive: false,
            auto_scroll_log: true,
            project_folder: None,
            project_files: Vec::new(),
            explorer_filter: String::new(),
            reload_active_after_scan: None,
            active_gmd: None,
            active_header: None,
            rows: Vec::new(),
            selected_row: None,
            loaded_from_txt: false,
            source_from_bak: false,
            active_has_txt_cached: false,
            active_has_bak_cached: false,
            search_query: String::new(),
            row_filter: RowFilter::All,
            rows_revision: 0,
            metrics_dirty: true,
            filter_dirty: true,
            cached_metrics: RowMetrics::default(),
            cached_filtered: Vec::new(),
            cached_filter_key: (String::new(), RowFilter::All),
            focus_target_editor: false,
            focus_search_box: false,
            scroll_to_selected: false,
            insert_br_trigger: false,
            insert_tag_token: None,
            last_editor_cursor: None,
            pending_confirmation: None,
            is_busy: false,
            worker_rx: None,
            progress_fraction: 0.0,
            progress_label: "Ready".to_string(),
            logs: Vec::new(),
            next_log_seq: 1,
            unread_warnings: 0,
            unread_errors: 0,
        };
        s.push_log(
            LogLevel::Info,
            "RE6 Localization Tool ready. Open a .gmd file or project folder to begin.",
        );
        s
    }
}

impl StudioState {
    pub fn push_log(&mut self, level: LogLevel, message: impl Into<String>) {
        let seq = self.next_log_seq;
        self.next_log_seq += 1;
        if !self.show_log_drawer {
            match level {
                LogLevel::Warning => self.unread_warnings += 1,
                LogLevel::Error => self.unread_errors += 1,
                _ => {}
            }
        }
        self.logs.push(UiLogEntry {
            seq,
            level,
            message: message.into(),
        });
        if self.logs.len() > 2500 {
            let drain = self.logs.len() - 2000;
            self.logs.drain(..drain);
        }
    }

    pub fn toggle_log_drawer(&mut self) {
        self.show_log_drawer = !self.show_log_drawer;
        if self.show_log_drawer {
            self.unread_warnings = 0;
            self.unread_errors = 0;
        }
    }

    pub fn active_txt_path(&self) -> Option<PathBuf> {
        self.active_gmd.as_deref().map(default_txt_path)
    }

    pub fn active_has_bak(&self) -> bool {
        self.active_has_bak_cached
    }

    pub fn refresh_active_disk_flags(&mut self) {
        if let Some(active_path) = self.active_gmd.as_deref() {
            self.active_has_txt_cached = default_txt_path(active_path).exists();
            self.active_has_bak_cached = backup_path_for(active_path).exists();
        } else {
            self.active_has_txt_cached = false;
            self.active_has_bak_cached = false;
        }
    }

    pub fn active_is_dirty(&self) -> bool {
        if self.metrics_dirty {
            self.rows.iter().any(|r| r.is_dirty())
        } else {
            self.cached_metrics.dirty
        }
    }

    pub fn invalidate_row_cache(&mut self) {
        self.rows_revision = self.rows_revision.wrapping_add(1);
        self.metrics_dirty = true;
        self.filter_dirty = true;
    }

    /// Recomputes cached row counters and filtered indices only when rows, search query, or filter changed.
    pub fn ensure_row_cache(&mut self) {
        if self.metrics_dirty {
            let mut m = RowMetrics::default();
            for row in &self.rows {
                if !row.is_empty_source() {
                    m.translatable += 1;
                    if row.is_translated() {
                        m.translated += 1;
                    } else {
                        m.untranslated += 1;
                    }
                }
                if row.is_edited() {
                    m.edited += 1;
                }
                if row.has_warning_or_error() {
                    m.warnings += 1;
                }
                if row.is_dirty() {
                    m.dirty = true;
                }
            }
            self.cached_metrics = m;
            self.metrics_dirty = false;
            self.filter_dirty = true;
        }

        if self.filter_dirty
            || self.cached_filter_key.0 != self.search_query
            || self.cached_filter_key.1 != self.row_filter
        {
            let q = self.search_query.trim().to_lowercase();
            let filter = self.row_filter;
            self.cached_filtered.clear();
            for (i, row) in self.rows.iter().enumerate() {
                let filter_ok = match filter {
                    RowFilter::All => true,
                    RowFilter::Untranslated => row.is_untranslated(),
                    RowFilter::Edited => row.is_edited(),
                    RowFilter::Warning => row.has_warning_or_error(),
                };
                if !filter_ok {
                    continue;
                }
                if !q.is_empty() && !row_matches_query(row, &q) {
                    continue;
                }
                self.cached_filtered.push(i);
            }
            self.cached_filter_key = (self.search_query.clone(), self.row_filter);
            self.filter_dirty = false;
        }
    }

    pub fn row_metrics(&mut self) -> RowMetrics {
        self.ensure_row_cache();
        self.cached_metrics
    }

    /// Read-only access to the already-refreshed filtered row slice (call `ensure_row_cache()` once upfront).
    pub fn cached_filtered(&self) -> &[usize] {
        &self.cached_filtered
    }

    pub fn sync_active_file_metrics(&mut self) {
        self.invalidate_row_cache();
        self.ensure_row_cache();
        let Some(active_path) = self.active_gmd.clone() else {
            return;
        };
        let m = self.cached_metrics;
        let has_txt = self.active_has_txt_cached;
        let has_bak = self.active_has_bak_cached;

        if let Some(item) = self
            .project_files
            .iter_mut()
            .find(|f| f.path == active_path)
        {
            item.total_entries = m.translatable;
            item.translated_entries = m.translated;
            item.dirty = m.dirty;
            item.warning_count = m.warnings;
            item.has_txt = has_txt;
            item.has_bak = has_bak;
        } else {
            self.project_files.push(ProjectFileEntry {
                display_name: file_name_display(&active_path),
                path: active_path,
                total_entries: m.translatable,
                translated_entries: m.translated,
                has_txt,
                has_bak,
                dirty: m.dirty,
                warning_count: m.warnings,
            });
        }
    }

    pub fn recompute_row_qa(&mut self, idx: usize) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.recompute_qa();
        }
        self.sync_active_file_metrics();
    }

    pub fn recompute_all_qa(&mut self) {
        for row in &mut self.rows {
            row.recompute_qa();
        }
        self.sync_active_file_metrics();
    }

    pub fn select_next_filtered(&mut self) {
        self.ensure_row_cache();
        if self.cached_filtered.is_empty() {
            return;
        }
        let next = match self.selected_row {
            Some(cur) => {
                if let Some(pos) = self.cached_filtered.iter().position(|&idx| idx == cur) {
                    self.cached_filtered[(pos + 1).min(self.cached_filtered.len() - 1)]
                } else {
                    self.cached_filtered[0]
                }
            }
            None => self.cached_filtered[0],
        };
        self.selected_row = Some(next);
        self.scroll_to_selected = true;
    }

    pub fn select_prev_filtered(&mut self) {
        self.ensure_row_cache();
        if self.cached_filtered.is_empty() {
            return;
        }
        let prev = match self.selected_row {
            Some(cur) => {
                if let Some(pos) = self.cached_filtered.iter().position(|&idx| idx == cur) {
                    self.cached_filtered[pos.saturating_sub(1)]
                } else {
                    self.cached_filtered[0]
                }
            }
            None => self.cached_filtered[0],
        };
        self.selected_row = Some(prev);
        self.scroll_to_selected = true;
    }

    /// Confirms the active row and jumps directly to the next untranslated row.
    pub fn confirm_and_jump_next_untranslated(&mut self) {
        let cur = match self.selected_row {
            Some(i) if i < self.rows.len() => i,
            _ => {
                self.jump_next_untranslated(None);
                return;
            }
        };

        self.rows[cur].confirmed = true;
        self.record_active_confirmed();
        self.recompute_row_qa(cur);
        self.jump_next_untranslated(Some(cur));
        self.focus_target_editor = true;
    }

    pub fn confirmed_file_key(&self, path: &Path) -> String {
        if let Some(folder) = &self.project_folder {
            if let Ok(rel) = path.strip_prefix(folder) {
                let normalized = rel.to_string_lossy().replace('\\', "/");
                if !normalized.is_empty() {
                    return normalized;
                }
            }
        }
        file_name_display(path)
    }

    pub fn record_active_confirmed(&mut self) {
        let Some(active) = self.active_gmd.clone() else {
            return;
        };
        let key = self.confirmed_file_key(&active);
        let indices: Vec<usize> = self
            .rows
            .iter()
            .filter(|r| r.confirmed && !r.is_empty_source())
            .map(|r| r.index)
            .collect();
        if indices.is_empty() {
            self.confirmed_by_file.remove(&key);
        } else {
            self.confirmed_by_file.insert(key, indices);
        }
    }

    /// Saves the active project directly into `.gmd` synchronously (used by Save & Continue prompts).
    pub fn save_project_gmd_sync(&mut self) -> bool {
        let Some(gmd_path) = self.active_gmd.clone() else {
            return false;
        };
        let texts: Vec<String> = self.rows.iter().map(|r| r.target.clone()).collect();
        match gmd_core::validate_rebuild_counts(&gmd_path, texts.len()) {
            Ok(v) if !v.matches() => {
                self.push_log(
                    LogLevel::Error,
                    format!(
                        "Save aborted: {} texts vs {} valid pointers in {}. Use Save .GMD (Ctrl+S) to confirm mismatched counts.",
                        v.text_count,
                        v.valid_pointers,
                        file_name_display(&gmd_path)
                    ),
                );
                return false;
            }
            Err(err) => {
                self.push_log(LogLevel::Error, format!("Validation failed before save: {err}"));
                return false;
            }
            Ok(_) => {}
        }
        let options = RebuildOptions {
            create_backup: self.create_backup,
        };
        match gmd_core::rebuild_gmd_file_from_texts(&gmd_path, &texts, &options) {
            Ok(report) => {
                if self.loaded_from_txt || default_txt_path(&gmd_path).exists() {
                    let companion = default_txt_path(&gmd_path);
                    if let Err(err) = gmd_core::write_txt_file(&companion, &texts) {
                        self.push_log(
                            LogLevel::Warning,
                            format!(
                                "Saved .gmd, but failed to sync companion {}: {err}",
                                companion.display()
                            ),
                        );
                    }
                }
                for r in &mut self.rows {
                    r.saved_target = r.target.clone();
                }
                if let Ok(reloaded_doc) = gmd_core::load_gmd_file(&gmd_path) {
                    self.active_header = Some(reloaded_doc.header);
                    for (row, entry) in self.rows.iter_mut().zip(reloaded_doc.entries.iter()) {
                        row.relative_offset = entry.relative_offset;
                        row.absolute_offset = entry.absolute_offset;
                    }
                }
                self.refresh_active_disk_flags();
                if self.active_has_bak_cached {
                    self.source_from_bak = true;
                }
                self.sync_active_file_metrics();
                self.push_log(
                    LogLevel::Success,
                    format!(
                        "Project saved to {} ({} ptrs, {} B).",
                        gmd_path.display(),
                        report.pointers_updated,
                        report.final_file_size
                    ),
                );
                true
            }
            Err(err) => {
                self.push_log(LogLevel::Error, format!("Failed to save .gmd: {err}"));
                false
            }
        }
    }

    /// Saves the active project in `.gmd` format to a chosen `.gmd` path.
    pub fn save_project_gmd_as(&mut self, output_path: PathBuf) -> bool {
        let Some(active_path) = self.active_gmd.clone() else {
            return false;
        };
        let target_path = if output_path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gmd"))
        {
            output_path
        } else {
            output_path.with_extension("gmd")
        };

        if target_path == active_path {
            return self.save_project_gmd_sync();
        }

        let original_bytes = match fs::read(&active_path) {
            Ok(b) => b,
            Err(err) => {
                self.push_log(
                    LogLevel::Error,
                    format!("Failed to read active .gmd for Save As: {err}"),
                );
                return false;
            }
        };
        let texts: Vec<String> = self.rows.iter().map(|r| r.target.clone()).collect();
        match gmd_core::rebuild_gmd_bytes(&original_bytes, &texts) {
            Ok((rebuilt_bytes, _valid, updated, _block_size, _logs)) => {
                match gmd_core::atomic_write_bytes(&target_path, &rebuilt_bytes) {
                    Ok(()) => {
                        self.push_log(
                            LogLevel::Success,
                            format!(
                                "Saved .gmd copy to {} ({updated} ptrs, {} B).",
                                target_path.display(),
                                rebuilt_bytes.len()
                            ),
                        );
                        true
                    }
                    Err(err) => {
                        self.push_log(
                            LogLevel::Error,
                            format!("Failed to write {}: {err}", target_path.display()),
                        );
                        false
                    }
                }
            }
            Err(err) => {
                self.push_log(LogLevel::Error, format!("Failed to rebuild .gmd copy: {err}"));
                false
            }
        }
    }

    pub fn find_replace_match_summary(&mut self) -> (usize, usize) {
        if self.fr_find.is_empty() {
            return (0, 0);
        }
        let hit = self.fr_summary_cache_key.as_ref().is_some_and(|(q, cs, rev)| {
            *cs == self.fr_case_sensitive && *rev == self.rows_revision && q == &self.fr_find
        });
        if !hit {
            let mut total_matches = 0usize;
            let mut row_hits = 0usize;
            for row in &self.rows {
                let count = count_occurrences(&row.target, &self.fr_find, self.fr_case_sensitive);
                if count > 0 {
                    total_matches += count;
                    row_hits += 1;
                }
            }
            self.cached_fr_summary = (total_matches, row_hits);
            self.fr_summary_cache_key =
                Some((self.fr_find.clone(), self.fr_case_sensitive, self.rows_revision));
        }
        self.cached_fr_summary
    }

    pub fn find_next_in_target(&mut self) -> bool {
        if self.fr_find.is_empty() || self.rows.is_empty() {
            return false;
        }
        let start = self
            .selected_row
            .map_or(0, |i| (i + 1) % self.rows.len());
        for step in 0..self.rows.len() {
            let idx = (start + step) % self.rows.len();
            if count_occurrences(&self.rows[idx].target, &self.fr_find, self.fr_case_sensitive) > 0
            {
                self.selected_row = Some(idx);
                self.scroll_to_selected = true;
                self.ensure_row_cache();
                if !self.cached_filtered.contains(&idx) {
                    self.row_filter = RowFilter::All;
                    self.search_query.clear();
                    self.filter_dirty = true;
                }
                return true;
            }
        }
        false
    }

    pub fn replace_in_selected_row(&mut self) -> usize {
        if self.fr_find.is_empty() || self.rows.is_empty() {
            return 0;
        }
        let Some(idx) = self.selected_row.filter(|&i| i < self.rows.len()) else {
            self.find_next_in_target();
            return 0;
        };
        let safe_rep = self
            .fr_replace
            .replace("\r\n", "[BR]")
            .replace(['\n', '\r'], "[BR]");
        let (replaced_text, count) = replace_occurrences(
            &self.rows[idx].target,
            &self.fr_find,
            &safe_rep,
            self.fr_case_sensitive,
        );
        if count > 0 {
            self.rows[idx].target = replaced_text;
            self.recompute_row_qa(idx);
            self.find_next_in_target();
        } else {
            self.find_next_in_target();
        }
        count
    }

    pub fn replace_all_in_active_file(&mut self) -> (usize, usize) {
        if self.fr_find.is_empty() {
            return (0, 0);
        }
        let safe_rep = self
            .fr_replace
            .replace("\r\n", "[BR]")
            .replace(['\n', '\r'], "[BR]");
        let mut total_count = 0usize;
        let mut touched_rows = 0usize;
        for row in &mut self.rows {
            let (replaced_text, count) =
                replace_occurrences(&row.target, &self.fr_find, &safe_rep, self.fr_case_sensitive);
            if count > 0 {
                row.target = replaced_text;
                total_count += count;
                touched_rows += 1;
            }
        }
        if total_count > 0 {
            self.recompute_all_qa();
            self.push_log(
                LogLevel::Success,
                format!("Find & Replace: {total_count} kecocokan diganti pada {touched_rows} baris."),
            );
        }
        (total_count, touched_rows)
    }

    fn select_untranslated_row(&mut self, idx: usize) {
        self.selected_row = Some(idx);
        self.scroll_to_selected = true;
        if matches!(self.row_filter, RowFilter::Edited | RowFilter::Warning) {
            self.row_filter = RowFilter::All;
        }
    }

    pub fn jump_next_untranslated(&mut self, after: Option<usize>) {
        if self.rows.is_empty() {
            return;
        }
        let q = self.search_query.trim().to_lowercase();
        let start = after.map_or(0, |i| (i + 1) % self.rows.len());

        // Prefer untranslated rows matching the active search query first so the jump stays visible.
        if !q.is_empty() {
            for step in 0..self.rows.len() {
                let idx = (start + step) % self.rows.len();
                let row = &self.rows[idx];
                if row.is_untranslated() && row_matches_query(row, &q) {
                    self.select_untranslated_row(idx);
                    return;
                }
            }
            self.push_log(
                LogLevel::Success,
                "Semua baris untranslated yang cocok dengan pencarian ini sudah selesai.",
            );
            return;
        }

        for step in 0..self.rows.len() {
            let idx = (start + step) % self.rows.len();
            if self.rows[idx].is_untranslated() {
                self.select_untranslated_row(idx);
                return;
            }
        }
        self.push_log(
            LogLevel::Success,
            "All translatable rows in this file are translated/confirmed.",
        );
    }

    /// Jumps to the next row that currently has an inline QA warning or error.
    pub fn jump_next_warning(&mut self, after: Option<usize>) {
        if self.rows.is_empty() {
            return;
        }
        let start = after.map_or(0, |i| (i + 1) % self.rows.len());
        for step in 0..self.rows.len() {
            let idx = (start + step) % self.rows.len();
            if self.rows[idx].has_warning_or_error() {
                self.selected_row = Some(idx);
                self.scroll_to_selected = true;
                self.ensure_row_cache();
                if !self.cached_filtered.contains(&idx) {
                    self.row_filter = RowFilter::Warning;
                    self.search_query.clear();
                    self.filter_dirty = true;
                }
                self.show_inspector = true;
                return;
            }
        }
        self.push_log(LogLevel::Info, "No QA warnings or errors in this file.");
    }

    pub fn revert_selected_row(&mut self) {
        if let Some(idx) = self.selected_row.filter(|&i| i < self.rows.len()) {
            let src = self.rows[idx].source.clone();
            self.rows[idx].target = src;
            self.rows[idx].confirmed = false;
            self.record_active_confirmed();
            self.recompute_row_qa(idx);
        }
    }

    pub fn copy_source_to_target_selected(&mut self) {
        if let Some(idx) = self.selected_row.filter(|&i| i < self.rows.len()) {
            let src = self.rows[idx].source.clone();
            self.rows[idx].target = src;
            self.recompute_row_qa(idx);
        }
    }

    pub fn request_open_gmd(
        &mut self,
        ctx: egui::Context,
        path: PathBuf,
        switch_to_single_mode: bool,
    ) {
        if self.active_gmd.as_ref() == Some(&path) && !self.active_is_dirty() {
            if switch_to_single_mode {
                self.workspace_mode = WorkspaceMode::Single;
            }
            return;
        }
        if self.active_gmd.is_some() && self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::OpenGmd {
                    path,
                    switch_to_single_mode,
                },
            });
            return;
        }
        if switch_to_single_mode {
            self.workspace_mode = WorkspaceMode::Single;
        }
        self.start_load_gmd(ctx, path);
    }

    pub fn request_close_active_file(&mut self) {
        if self.active_gmd.is_some() && self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::CloseActive,
            });
            return;
        }
        self.close_active_file();
    }

    pub fn request_exit_app(&mut self, ctx: &egui::Context) {
        if self.active_gmd.is_some() && self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::ExitApp,
            });
            return;
        }
        self.allow_exit_without_prompt = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn execute_discard_target(&mut self, ctx: egui::Context, target: DiscardTarget) {
        match target {
            DiscardTarget::OpenGmd {
                path,
                switch_to_single_mode,
            } => {
                if switch_to_single_mode {
                    self.workspace_mode = WorkspaceMode::Single;
                }
                self.start_load_gmd(ctx, path);
            }
            DiscardTarget::CloseActive => self.close_active_file(),
            DiscardTarget::ExitApp => {
                self.allow_exit_without_prompt = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            DiscardTarget::RebuildFromTxt(txt_path) => {
                self.proceed_rebuild_from_txt_file(ctx, txt_path);
            }
            DiscardTarget::BatchRebuild => {
                self.proceed_batch_rebuild(ctx);
            }
        }
    }

    pub fn close_active_file(&mut self) {
        if let Some(active_path) = self.active_gmd.take() {
            if let Some(item) = self
                .project_files
                .iter_mut()
                .find(|f| f.path == active_path)
            {
                item.dirty = false;
            }
        }
        self.active_header = None;
        self.rows.clear();
        self.selected_row = None;
        self.loaded_from_txt = false;
        self.source_from_bak = false;
        self.active_has_txt_cached = false;
        self.active_has_bak_cached = false;
        self.search_query.clear();
        self.row_filter = RowFilter::All;
        self.insert_br_trigger = false;
        self.insert_tag_token = None;
        self.last_editor_cursor = None;
        self.invalidate_row_cache();
        self.ensure_row_cache();
        self.push_log(LogLevel::Info, "File aktif ditutup.");
    }

    pub fn format_logs_dump(&self) -> String {
        self.logs
            .iter()
            .map(|l| format!("#{:03} [{:?}] {}", l.seq, l.level, l.message))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Applies a newly loaded GMD document to state, preserving selection and manual
    /// `confirmed` marks when reloading the exact same file (e.g. after Rebuild/Save).
    pub fn apply_document_loaded(
        &mut self,
        path: PathBuf,
        header: GmdHeaderInfo,
        mut rows: Vec<TranslationRow>,
        loaded_from_txt: bool,
        source_from_bak: bool,
    ) {
        let is_same_file = self.active_gmd.as_ref() == Some(&path);
        let file_key = self.confirmed_file_key(&path);
        let fallback_key = file_name_display(&path);
        if is_same_file {
            for (i, new_row) in rows.iter_mut().enumerate() {
                if let Some(old_row) = self.rows.get(i) {
                    if old_row.confirmed && old_row.target == new_row.target {
                        new_row.confirmed = true;
                    }
                }
            }
        } else if let Some(saved_confirmed) = self
            .confirmed_by_file
            .get(&file_key)
            .or_else(|| self.confirmed_by_file.get(&fallback_key))
        {
            for &idx in saved_confirmed {
                if let Some(row) = rows.get_mut(idx) {
                    row.confirmed = true;
                }
            }
        }

        for row in &mut rows {
            row.recompute_qa();
        }

        if is_same_file {
            self.selected_row = if rows.is_empty() {
                None
            } else {
                Some(
                    self.selected_row
                        .unwrap_or(0)
                        .min(rows.len().saturating_sub(1)),
                )
            };
            self.scroll_to_selected = false;
        } else {
            self.selected_row = if rows.is_empty() { None } else { Some(0) };
            self.scroll_to_selected = true;
            self.search_query.clear();
            self.row_filter = RowFilter::All;
        }

        self.active_gmd = Some(path);
        self.active_header = Some(header);
        self.rows = rows;
        self.loaded_from_txt = loaded_from_txt;
        self.source_from_bak = source_from_bak;
        self.insert_br_trigger = false;
        self.insert_tag_token = None;
        self.last_editor_cursor = None;
        self.refresh_active_disk_flags();
        self.sync_active_file_metrics();
    }

    pub fn poll_worker(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        let mut disconnected = false;
        let mut post_action = PostFinishAction::None;

        let mut events = Vec::new();
        if let Some(rx) = &self.worker_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        for ev in events {
            match ev {
                WorkerEvent::Log(level, msg) => self.push_log(level, msg),
                WorkerEvent::Progress {
                    current,
                    total,
                    label,
                } => {
                    self.progress_fraction = if total == 0 {
                        0.0
                    } else {
                        (current as f32 / total as f32).clamp(0.0, 1.0)
                    };
                    self.progress_label = label;
                }
                WorkerEvent::DocumentLoaded {
                    path,
                    header,
                    rows,
                    loaded_from_txt,
                    source_from_bak,
                } => {
                    self.apply_document_loaded(
                        path,
                        header,
                        rows,
                        loaded_from_txt,
                        source_from_bak,
                    );
                }
                WorkerEvent::ProjectScanned { folder, files } => {
                    self.project_folder = Some(folder);
                    self.project_files = files;
                    self.show_explorer = true;
                }
                WorkerEvent::Finished {
                    summary,
                    ok,
                    post_action: action,
                } => {
                    self.progress_fraction = if ok { 1.0 } else { 0.0 };
                    self.progress_label = summary;
                    post_action = action;
                    finished = true;
                }
            }
        }

        if finished {
            self.is_busy = false;
            self.worker_rx = None;
            match post_action {
                PostFinishAction::BatchValidationReady { files, mismatches } => {
                    if files.is_empty() {
                        self.push_log(
                            LogLevel::Warning,
                            "Tidak ada pasangan .gmd + .txt di Project Explorer untuk Batch Rebuild.",
                        );
                    } else if !mismatches.is_empty() {
                        self.push_log(
                            LogLevel::Warning,
                            format!(
                                "Ditemukan {} file batch dengan jumlah teks != pointer valid. Menunggu konfirmasi.",
                                mismatches.len()
                            ),
                        );
                        self.pending_confirmation =
                            Some(PendingAction::BatchRebuild { files, mismatches });
                    } else {
                        self.execute_batch_rebuild(ctx.clone(), files);
                    }
                }
                PostFinishAction::RefreshActiveFile {
                    path,
                    prefer_gmd_over_txt,
                } => {
                    if self.active_gmd.as_ref() == Some(&path) {
                        self.start_load_gmd_with_options(ctx.clone(), path, prefer_gmd_over_txt);
                    } else {
                        self.sync_active_file_metrics();
                    }
                }
                PostFinishAction::RefreshProjectFolder {
                    reload_active,
                    prefer_gmd_over_txt,
                } => {
                    if let Some(folder) = self.project_folder.clone() {
                        self.reload_active_after_scan = if reload_active {
                            Some(prefer_gmd_over_txt)
                        } else {
                            None
                        };
                        self.start_scan_project_folder(ctx.clone(), folder);
                    } else if reload_active {
                        if let Some(active) = self.active_gmd.clone() {
                            self.start_load_gmd_with_options(
                                ctx.clone(),
                                active,
                                prefer_gmd_over_txt,
                            );
                        } else {
                            self.sync_active_file_metrics();
                        }
                    } else {
                        self.sync_active_file_metrics();
                    }
                }
                PostFinishAction::ProjectScanned => {
                    self.refresh_active_disk_flags();
                    if let Some(prefer_gmd_over_txt) = self.reload_active_after_scan.take() {
                        if let Some(active) = self
                            .active_gmd
                            .clone()
                            .filter(|p| self.project_files.iter().any(|f| &f.path == p))
                        {
                            self.start_load_gmd_with_options(
                                ctx.clone(),
                                active,
                                prefer_gmd_over_txt,
                            );
                        } else {
                            self.sync_active_file_metrics();
                        }
                    } else {
                        self.sync_active_file_metrics();
                    }
                }
                PostFinishAction::None => {
                    self.reload_active_after_scan = None;
                    self.sync_active_file_metrics();
                }
            }
        } else if disconnected {
            // Recover cleanly if a background thread panicked or exited without sending Finished.
            self.is_busy = false;
            self.worker_rx = None;
            self.reload_active_after_scan = None;
            self.progress_fraction = 0.0;
            self.progress_label = "Worker terhenti tak terduga".to_string();
            self.push_log(
                LogLevel::Error,
                "Proses background terhenti tak terduga. Status UI dipulihkan.",
            );
        }

        if self.is_busy {
            ctx.request_repaint();
        }
    }

    #[cfg(test)]
    pub fn attach_test_worker_rx(&mut self, rx: Receiver<WorkerEvent>) {
        self.is_busy = true;
        self.worker_rx = Some(rx);
    }

    fn spawn_worker<F>(&mut self, ctx: egui::Context, label: impl Into<String>, job: F)
    where
        F: FnOnce(mpsc::Sender<WorkerEvent>, egui::Context) + Send + 'static,
    {
        if self.is_busy {
            self.push_log(
                LogLevel::Warning,
                "Masih ada proses berjalan di background. Tunggu sampai selesai.",
            );
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.is_busy = true;
        self.progress_fraction = 0.0;
        self.progress_label = label.into();
        self.worker_rx = Some(rx);
        thread::spawn(move || job(tx, ctx));
    }

    pub fn start_load_gmd(&mut self, ctx: egui::Context, gmd_path: PathBuf) {
        self.start_load_gmd_with_options(ctx, gmd_path, false);
    }

    pub fn start_load_gmd_with_options(
        &mut self,
        ctx: egui::Context,
        gmd_path: PathBuf,
        prefer_gmd_over_txt: bool,
    ) {
        self.spawn_worker(
            ctx,
            format!("Membuka {}...", file_name_display(&gmd_path)),
            move |tx, ctx| {
                let _ = tx.send(WorkerEvent::Progress {
                    current: 0,
                    total: 1,
                    label: format!("Membaca {}", file_name_display(&gmd_path)),
                });
                ctx.request_repaint();

                match load_gmd_pair_texts(&gmd_path, prefer_gmd_over_txt) {
                    Ok(pair) => {
                        forward_core_logs(&tx, &pair.doc.logs);
                        forward_core_logs(&tx, &pair.extra_logs);

                        let rows: Vec<TranslationRow> = pair
                            .doc
                            .entries
                            .iter()
                            .enumerate()
                            .map(|(i, gmd_entry)| {
                                let source = pair.sources[i].clone();
                                let target = pair.targets[i].clone();
                                let confirmed = !source.trim().is_empty() && target != source;
                                TranslationRow {
                                    index: gmd_entry.index,
                                    pointer_index: gmd_entry.pointer_index,
                                    relative_offset: gmd_entry.relative_offset,
                                    absolute_offset: gmd_entry.absolute_offset,
                                    raw_status: gmd_entry.status,
                                    source,
                                    saved_target: target.clone(),
                                    target,
                                    confirmed,
                                    issues: Vec::new(),
                                }
                            })
                            .collect();

                        let total = rows.len();
                        let loaded_from_txt = pair.loaded_from_txt;
                        let _ = tx.send(WorkerEvent::DocumentLoaded {
                            path: gmd_path.clone(),
                            header: pair.doc.header,
                            rows,
                            loaded_from_txt,
                            source_from_bak: pair.source_from_bak,
                        });
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Success,
                            format!(
                                "Dimuat: {} ({total} entri{})",
                                file_name_display(&gmd_path),
                                if loaded_from_txt { ", Target dari .txt" } else { "" }
                            ),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: format!("{} ({total} entri)", file_name_display(&gmd_path)),
                            ok: true,
                            post_action: PostFinishAction::None,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Gagal membuka {}: {err}", gmd_path.display()),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: "Gagal membuka file GMD".to_string(),
                            ok: false,
                            post_action: PostFinishAction::None,
                        });
                    }
                }
                ctx.request_repaint();
            },
        );
    }

    pub fn start_scan_project_folder(&mut self, ctx: egui::Context, folder: PathBuf) {
        let recursive = self.batch_recursive;
        let confirmed_snapshot = self.confirmed_by_file.clone();
        self.spawn_worker(
            ctx,
            format!("Memindai {}...", file_name_display(&folder)),
            move |tx, ctx| {
                let files = match collect_gmd_files(&folder, recursive) {
                    Ok(f) => f,
                    Err(err) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Gagal memindai folder: {err}"),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: "Scan folder gagal".to_string(),
                            ok: false,
                            post_action: PostFinishAction::None,
                        });
                        ctx.request_repaint();
                        return;
                    }
                };

                let total = files.len();
                let mut entries = Vec::with_capacity(total);

                for (i, path) in files.into_iter().enumerate() {
                    let display_name = path
                        .strip_prefix(&folder)
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|_| file_name_display(&path));
                    let _ = tx.send(WorkerEvent::Progress {
                        current: i,
                        total: total.max(1),
                        label: format!("Scan [{}/{}]: {display_name}", i + 1, total),
                    });

                    let has_txt = default_txt_path(&path).exists();
                    let has_bak = backup_path_for(&path).exists();

                    let rel_key = path
                        .strip_prefix(&folder)
                        .ok()
                        .map(|p| p.to_string_lossy().replace('\\', "/"));
                    let fallback_key = file_name_display(&path);
                    let confirmed_indices = rel_key
                        .as_deref()
                        .and_then(|k| confirmed_snapshot.get(k))
                        .or_else(|| confirmed_snapshot.get(&fallback_key))
                        .map(Vec::as_slice);

                    // Unified progress calculation for Project Explorer (including confirmed marks)
                    let (total_entries, translated_entries, warning_count) =
                        estimate_file_progress(&path, confirmed_indices);

                    entries.push(ProjectFileEntry {
                        path,
                        display_name,
                        total_entries,
                        translated_entries,
                        has_txt,
                        has_bak,
                        dirty: false,
                        warning_count,
                    });
                }

                let count = entries.len();
                let _ = tx.send(WorkerEvent::ProjectScanned {
                    folder: folder.clone(),
                    files: entries,
                });
                let _ = tx.send(WorkerEvent::Log(
                    LogLevel::Info,
                    format!("Project Explorer: {count} file .gmd ditemukan di {}", folder.display()),
                ));
                let _ = tx.send(WorkerEvent::Finished {
                    summary: format!("{count} file .gmd dimuat"),
                    ok: true,
                    post_action: PostFinishAction::ProjectScanned,
                });
                ctx.request_repaint();
            },
        );
    }

    pub fn start_extract_active(&mut self, ctx: egui::Context) {
        let Some(gmd_path) = self.active_gmd.clone() else {
            return;
        };
        let txt_path = default_txt_path(&gmd_path);
        // Protect existing companion `.txt` or unsaved edits from accidental overwrite.
        if txt_path.exists() || self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmExtractOverwrite {
                gmd_path,
                txt_path,
            });
            return;
        }
        self.execute_extract_active(ctx, gmd_path, txt_path);
    }

    pub fn execute_extract_active(
        &mut self,
        ctx: egui::Context,
        gmd_path: PathBuf,
        txt_path: PathBuf,
    ) {
        self.spawn_worker(
            ctx,
            format!("Ekstrak {}...", file_name_display(&gmd_path)),
            move |tx, ctx| {
                match gmd_core::extract_gmd_to_txt(&gmd_path, Some(&txt_path)) {
                    Ok(report) => {
                        forward_core_logs(&tx, &report.logs);
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: format!(
                                "Ekstrak selesai ({} teks -> {})",
                                report.extracted_count,
                                file_name_display(&report.txt_path)
                            ),
                            ok: true,
                            post_action: PostFinishAction::RefreshActiveFile {
                                path: gmd_path,
                                prefer_gmd_over_txt: false,
                            },
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Ekstrak gagal: {err}"),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: "Ekstrak gagal".to_string(),
                            ok: false,
                            post_action: PostFinishAction::None,
                        });
                    }
                }
                ctx.request_repaint();
            },
        );
    }

    /// Saves current Target column to companion `.txt` (or chosen path).
    /// Marks rows as synced ONLY when saving to the active file's companion `.txt`.
    /// Returns `true` when the file was written successfully.
    pub fn export_target_to_txt(&mut self, output_path: Option<PathBuf>) -> bool {
        let companion_txt = self.active_txt_path();
        let is_companion = output_path.is_none() || output_path == companion_txt;
        let Some(target_path) = output_path.or(companion_txt) else {
            return false;
        };
        let texts: Vec<String> = self.rows.iter().map(|r| r.target.clone()).collect();
        match gmd_core::write_txt_file(&target_path, &texts) {
            Ok(()) => {
                if is_companion {
                    for r in &mut self.rows {
                        r.saved_target = r.target.clone();
                    }
                    self.loaded_from_txt = true;
                    self.refresh_active_disk_flags();
                    self.sync_active_file_metrics();
                    self.push_log(
                        LogLevel::Success,
                        format!(
                            "Target ({} baris) disimpan ke {}",
                            texts.len(),
                            target_path.display()
                        ),
                    );
                } else {
                    self.push_log(
                        LogLevel::Success,
                        format!(
                            "Salinan Target ({} baris) diekspor ke {} (status file aktif tetap Unsaved)",
                            texts.len(),
                            target_path.display()
                        ),
                    );
                }
                true
            }
            Err(err) => {
                self.push_log(
                    LogLevel::Error,
                    format!("Gagal ekspor .txt: {err}"),
                );
                false
            }
        }
    }

    pub fn import_txt_into_targets(&mut self, txt_path: &Path) {
        if self.rows.is_empty() {
            self.push_log(
                LogLevel::Warning,
                "Buka file .gmd terlebih dahulu sebelum mengimpor .txt ke kolom Target.",
            );
            return;
        }
        match gmd_core::read_txt_file(txt_path) {
            Ok(texts) => {
                let apply_count = texts.len().min(self.rows.len());
                for i in 0..apply_count {
                    self.rows[i].target = texts[i].clone();
                    if !self.rows[i].is_empty_source() && self.rows[i].target != self.rows[i].source
                    {
                        self.rows[i].confirmed = true;
                    }
                }
                self.record_active_confirmed();
                self.recompute_all_qa();
                if texts.len() != self.rows.len() {
                    self.push_log(
                        LogLevel::Warning,
                        format!(
                            "Impor .txt selesai dengan perbedaan jumlah: {} baris di .txt vs {} pointer valid di .gmd ({apply_count} diterapkan).",
                            texts.len(),
                            self.rows.len()
                        ),
                    );
                } else {
                    self.push_log(
                        LogLevel::Success,
                        format!(
                            "Berhasil impor {apply_count} baris Target dari {}",
                            txt_path.display()
                        ),
                    );
                }
            }
            Err(err) => {
                self.push_log(LogLevel::Error, format!("Gagal impor .txt: {err}"));
            }
        }
    }

    pub fn export_bilingual_csv_file(&mut self, csv_path: &Path) {
        let rows_ref: Vec<(usize, usize, &str, &str)> = self
            .rows
            .iter()
            .map(|r| (r.index, r.pointer_index, r.source.as_str(), r.target.as_str()))
            .collect();
        let csv = qa::export_bilingual_csv(&rows_ref);
        match gmd_core::atomic_write_bytes(csv_path, csv.as_bytes()) {
            Ok(()) => self.push_log(
                LogLevel::Success,
                format!(
                    "CSV bilingual ({} baris) disimpan ke {}",
                    rows_ref.len(),
                    csv_path.display()
                ),
            ),
            Err(err) => self.push_log(LogLevel::Error, format!("Gagal ekspor CSV: {err}")),
        }
    }

    pub fn import_bilingual_csv_file(&mut self, csv_path: &Path) {
        match fs::read_to_string(csv_path) {
            Ok(content) => {
                let pairs = qa::parse_bilingual_csv_targets(&content);
                let mut updated = 0usize;
                for (idx, tgt) in pairs {
                    if let Some(row) = self.rows.get_mut(idx) {
                        row.target = tgt;
                        if !row.is_empty_source() && row.target != row.source {
                            row.confirmed = true;
                        }
                        updated += 1;
                    }
                }
                self.record_active_confirmed();
                self.recompute_all_qa();
                if updated == 0 {
                    self.push_log(
                        LogLevel::Warning,
                        format!(
                            "Impor CSV selesai: 0 baris cocok untuk diperbarui dari {} (periksa format kolom index,ptr,source,target).",
                            csv_path.display()
                        ),
                    );
                } else {
                    self.push_log(
                        LogLevel::Success,
                        format!(
                            "Impor CSV selesai: {updated} baris Target diperbarui dari {}",
                            csv_path.display()
                        ),
                    );
                }
            }
            Err(err) => self.push_log(LogLevel::Error, format!("Gagal membaca CSV: {err}")),
        }
    }

    /// Rebuilds the active `.gmd` from the current Target column (also syncing `.txt` if desired).
    pub fn request_rebuild_active(&mut self, ctx: egui::Context) {
        let Some(gmd_path) = self.active_gmd.clone() else {
            return;
        };
        let texts: Vec<String> = self.rows.iter().map(|r| r.target.clone()).collect();
        match gmd_core::validate_rebuild_counts(&gmd_path, texts.len()) {
            Ok(v) if !v.matches() => {
                self.push_log(
                    LogLevel::Warning,
                    format!(
                        "Validasi rebuild: {} teks vs {} pointer valid. Menunggu konfirmasi.",
                        v.text_count, v.valid_pointers
                    ),
                );
                self.pending_confirmation = Some(PendingAction::SingleRebuild {
                    gmd_path,
                    texts,
                    valid_pointers: v.valid_pointers,
                    text_count: v.text_count,
                    source_label: "Target Editor".to_string(),
                    sync_companion_txt: true,
                });
            }
            Ok(_) => self.execute_single_rebuild(ctx, gmd_path, texts, true),
            Err(err) => self.push_log(LogLevel::Error, format!("Validasi gagal: {err}")),
        }
    }

    pub fn request_rebuild_from_txt_file(&mut self, ctx: egui::Context, txt_path: PathBuf) {
        if self.active_gmd.is_none() {
            return;
        }
        if self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::RebuildFromTxt(txt_path),
            });
            return;
        }
        self.proceed_rebuild_from_txt_file(ctx, txt_path);
    }

    fn proceed_rebuild_from_txt_file(&mut self, ctx: egui::Context, txt_path: PathBuf) {
        let Some(gmd_path) = self.active_gmd.clone() else {
            return;
        };
        let texts = match gmd_core::read_txt_file(&txt_path) {
            Ok(t) => t,
            Err(err) => {
                self.push_log(LogLevel::Error, format!("{err}"));
                return;
            }
        };
        let is_companion = txt_path == default_txt_path(&gmd_path);
        match gmd_core::validate_rebuild_counts(&gmd_path, texts.len()) {
            Ok(v) if !v.matches() => {
                self.pending_confirmation = Some(PendingAction::SingleRebuild {
                    gmd_path,
                    texts,
                    valid_pointers: v.valid_pointers,
                    text_count: v.text_count,
                    source_label: file_name_display(&txt_path),
                    sync_companion_txt: is_companion,
                });
            }
            Ok(_) => self.execute_single_rebuild(ctx, gmd_path, texts, is_companion),
            Err(err) => self.push_log(LogLevel::Error, format!("Validasi gagal: {err}")),
        }
    }

    pub fn execute_single_rebuild(
        &mut self,
        ctx: egui::Context,
        gmd_path: PathBuf,
        texts: Vec<String>,
        sync_companion_txt: bool,
    ) {
        let options = RebuildOptions {
            create_backup: self.create_backup,
        };
        let also_sync_txt =
            sync_companion_txt && (self.loaded_from_txt || default_txt_path(&gmd_path).exists());
        self.spawn_worker(
            ctx,
            format!("Rebuild {}...", file_name_display(&gmd_path)),
            move |tx, ctx| {
                let _ = tx.send(WorkerEvent::Progress {
                    current: 0,
                    total: 1,
                    label: format!("Rebuild {}", file_name_display(&gmd_path)),
                });
                ctx.request_repaint();

                match gmd_core::rebuild_gmd_file_from_texts(&gmd_path, &texts, &options) {
                    Ok(report) => {
                        let mut prefer_gmd_on_reload = !sync_companion_txt;
                        if also_sync_txt {
                            let companion = default_txt_path(&gmd_path);
                            if let Err(err) = gmd_core::write_txt_file(&companion, &texts) {
                                prefer_gmd_on_reload = true;
                                let _ = tx.send(WorkerEvent::Log(
                                    LogLevel::Warning,
                                    format!(
                                        "GMD berhasil di-rebuild, tetapi gagal menyinkronkan {}: {err}",
                                        companion.display()
                                    ),
                                ));
                            }
                        }
                        forward_core_logs(&tx, &report.logs);
                        let bak_tag = if report.backup_path.is_some() {
                            ", backup OK"
                        } else {
                            ""
                        };
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: format!(
                                "Rebuild sukses ({} ptr, {} B{bak_tag})",
                                report.pointers_updated, report.final_file_size
                            ),
                            ok: true,
                            post_action: PostFinishAction::RefreshActiveFile {
                                path: gmd_path,
                                prefer_gmd_over_txt: prefer_gmd_on_reload,
                            },
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Rebuild gagal: {err}"),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: "Rebuild gagal".to_string(),
                            ok: false,
                            post_action: PostFinishAction::None,
                        });
                    }
                }
                ctx.request_repaint();
            },
        );
    }

    pub fn start_restore_active_backup(&mut self, _ctx: egui::Context) {
        let Some(gmd_path) = self.active_gmd.clone() else {
            return;
        };
        self.pending_confirmation = Some(PendingAction::ConfirmRestoreBackup { gmd_path });
    }

    pub fn execute_restore_active_backup(&mut self, ctx: egui::Context, gmd_path: PathBuf) {
        self.spawn_worker(
            ctx,
            format!("Restore {}...", file_name_display(&gmd_path)),
            move |tx, ctx| {
                match gmd_core::restore_backup(&gmd_path) {
                    Ok(bak) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Success,
                            format!("Backup dipulihkan: {} -> {}", bak.display(), gmd_path.display()),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: "Backup dipulihkan".to_string(),
                            ok: true,
                            post_action: PostFinishAction::RefreshActiveFile {
                                path: gmd_path,
                                prefer_gmd_over_txt: true,
                            },
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Gagal restore backup: {err}"),
                        ));
                        let _ = tx.send(WorkerEvent::Finished {
                            summary: "Restore gagal".to_string(),
                            ok: false,
                            post_action: PostFinishAction::None,
                        });
                    }
                }
                ctx.request_repaint();
            },
        );
    }

    pub fn start_batch_extract(&mut self, ctx: egui::Context) {
        let files: Vec<PathBuf> = self.project_files.iter().map(|f| f.path.clone()).collect();
        if files.is_empty() {
            self.push_log(LogLevel::Warning, "Tidak ada file .gmd di Project Explorer.");
            return;
        }
        let existing_txt_count = files
            .iter()
            .filter(|p| default_txt_path(p).exists())
            .count();
        if existing_txt_count > 0 || self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmBatchExtractOverwrite {
                files,
                existing_txt_count,
            });
            return;
        }
        self.execute_batch_extract(ctx, files);
    }

    pub fn execute_batch_extract(&mut self, ctx: egui::Context, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        self.spawn_worker(ctx, "Batch Extract...", move |tx, ctx| {
            let total = files.len();
            let (mut ok_count, mut err_count) = (0usize, 0usize);
            for (idx, path) in files.iter().enumerate() {
                let name = file_name_display(path);
                let _ = tx.send(WorkerEvent::Progress {
                    current: idx,
                    total,
                    label: format!("Extract [{}/{}]: {name}", idx + 1, total),
                });
                ctx.request_repaint();
                match gmd_core::extract_gmd_to_txt(path, None) {
                    Ok(report) => {
                        ok_count += 1;
                        let level = if report.decoding_errors > 0 {
                            LogLevel::Warning
                        } else {
                            LogLevel::Success
                        };
                        let _ = tx.send(WorkerEvent::Log(
                            level,
                            format!(
                                "[{}/{}] Ekstrak {name}: {} teks",
                                idx + 1,
                                total,
                                report.extracted_count
                            ),
                        ));
                    }
                    Err(err) => {
                        err_count += 1;
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("[{}/{}] Gagal ekstrak {name}: {err}", idx + 1, total),
                        ));
                    }
                }
            }
            let _ = tx.send(WorkerEvent::Finished {
                summary: format!("Batch Extract: {ok_count} sukses, {err_count} gagal"),
                ok: err_count == 0,
                post_action: PostFinishAction::RefreshProjectFolder {
                    reload_active: false,
                    prefer_gmd_over_txt: false,
                },
            });
            ctx.request_repaint();
        });
    }

    /// Validates all batch `.gmd` + `.txt` pairs off the UI thread before showing modal or rebuilding.
    pub fn request_batch_rebuild(&mut self, ctx: egui::Context) {
        if self.project_files.is_empty() {
            self.push_log(
                LogLevel::Warning,
                "Tidak ada file .gmd di Project Explorer untuk Batch Rebuild.",
            );
            return;
        }
        if self.active_gmd.is_some() && self.active_is_dirty() {
            self.pending_confirmation = Some(PendingAction::ConfirmDiscardUnsaved {
                target: DiscardTarget::BatchRebuild,
            });
            return;
        }
        self.proceed_batch_rebuild(ctx);
    }

    fn proceed_batch_rebuild(&mut self, ctx: egui::Context) {
        let candidates: Vec<PathBuf> = self.project_files.iter().map(|f| f.path.clone()).collect();
        if candidates.is_empty() {
            return;
        }

        self.spawn_worker(ctx, "Validasi file batch...", move |tx, ctx| {
            let total = candidates.len();
            let mut valid_files = Vec::new();
            let mut mismatches = Vec::new();

            for (idx, path) in candidates.into_iter().enumerate() {
                let txt_path = default_txt_path(&path);
                if !txt_path.exists() {
                    continue;
                }
                let name = file_name_display(&path);
                let _ = tx.send(WorkerEvent::Progress {
                    current: idx,
                    total: total.max(1),
                    label: format!("Validasi [{}/{}]: {name}", idx + 1, total),
                });
                ctx.request_repaint();

                match (
                    gmd_core::read_txt_file(&txt_path),
                    gmd_core::inspect_gmd_file(&path),
                ) {
                    (Ok(texts), Ok(header)) => {
                        if texts.len() != header.valid_pointers {
                            mismatches.push(BatchMismatchItem {
                                file_name: name,
                                valid_pointers: header.valid_pointers,
                                text_count: texts.len(),
                            });
                        }
                        valid_files.push(path);
                    }
                    (Err(err), _) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Validasi dilewati ({name}): gagal membaca .txt: {err}"),
                        ));
                    }
                    (_, Err(err)) => {
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("Validasi dilewati ({name}): gagal membaca .gmd: {err}"),
                        ));
                    }
                }
            }

            let count = valid_files.len();
            let _ = tx.send(WorkerEvent::Finished {
                summary: format!("Validasi selesai ({count} file siap)"),
                ok: true,
                post_action: PostFinishAction::BatchValidationReady {
                    files: valid_files,
                    mismatches,
                },
            });
            ctx.request_repaint();
        });
    }

    pub fn execute_batch_rebuild(&mut self, ctx: egui::Context, files: Vec<PathBuf>) {
        let options = RebuildOptions {
            create_backup: self.create_backup,
        };
        self.spawn_worker(ctx, "Batch Rebuild...", move |tx, ctx| {
            let total = files.len();
            let (mut ok_count, mut err_count) = (0usize, 0usize);
            for (idx, path) in files.iter().enumerate() {
                let name = file_name_display(path);
                let _ = tx.send(WorkerEvent::Progress {
                    current: idx,
                    total,
                    label: format!("Rebuild [{}/{}]: {name}", idx + 1, total),
                });
                ctx.request_repaint();
                match gmd_core::rebuild_gmd_file_from_txt(path, None, &options) {
                    Ok(report) => {
                        ok_count += 1;
                        let level = if report.texts_written != report.valid_pointers {
                            LogLevel::Warning
                        } else {
                            LogLevel::Success
                        };
                        let _ = tx.send(WorkerEvent::Log(
                            level,
                            format!(
                                "[{}/{}] Rebuild {name}: {} ptr, {} B",
                                idx + 1,
                                total,
                                report.pointers_updated,
                                report.final_file_size
                            ),
                        ));
                    }
                    Err(err) => {
                        err_count += 1;
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("[{}/{}] Gagal rebuild {name}: {err}", idx + 1, total),
                        ));
                    }
                }
            }
            let _ = tx.send(WorkerEvent::Finished {
                summary: format!("Batch Rebuild: {ok_count} sukses, {err_count} gagal"),
                ok: err_count == 0,
                post_action: PostFinishAction::RefreshProjectFolder {
                    reload_active: true,
                    prefer_gmd_over_txt: false,
                },
            });
            ctx.request_repaint();
        });
    }

    pub fn start_batch_restore(&mut self, _ctx: egui::Context) {
        let files: Vec<PathBuf> = self
            .project_files
            .iter()
            .map(|f| f.path.clone())
            .filter(|p| backup_path_for(p).exists())
            .collect();
        if files.is_empty() {
            self.push_log(LogLevel::Warning, "Tidak ada file .gmd.bak untuk dipulihkan.");
            return;
        }
        self.pending_confirmation = Some(PendingAction::ConfirmBatchRestore { files });
    }

    pub fn execute_batch_restore(&mut self, ctx: egui::Context, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        self.spawn_worker(ctx, "Batch Restore...", move |tx, ctx| {
            let total = files.len();
            let (mut ok_count, mut err_count) = (0usize, 0usize);
            for (idx, path) in files.iter().enumerate() {
                let name = file_name_display(path);
                let _ = tx.send(WorkerEvent::Progress {
                    current: idx,
                    total,
                    label: format!("Restore [{}/{}]: {name}", idx + 1, total),
                });
                ctx.request_repaint();
                match gmd_core::restore_backup(path) {
                    Ok(_) => {
                        ok_count += 1;
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Success,
                            format!("[{}/{}] Dipulihkan: {name}", idx + 1, total),
                        ));
                    }
                    Err(err) => {
                        err_count += 1;
                        let _ = tx.send(WorkerEvent::Log(
                            LogLevel::Error,
                            format!("[{}/{}] Gagal restore {name}: {err}", idx + 1, total),
                        ));
                    }
                }
            }
            let _ = tx.send(WorkerEvent::Finished {
                summary: format!("Batch Restore: {ok_count} sukses, {err_count} gagal"),
                ok: err_count == 0,
                post_action: PostFinishAction::RefreshProjectFolder {
                    reload_active: true,
                    prefer_gmd_over_txt: true,
                },
            });
            ctx.request_repaint();
        });
    }

    pub fn open_workspace_folder(&mut self) {
        let dir = self
            .active_gmd
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.project_folder.clone());
        let Some(dir) = dir else {
            self.push_log(LogLevel::Warning, "Belum ada file atau folder yang dibuka.");
            return;
        };
        if let Err(err) = open_folder_in_os(&dir) {
            self.push_log(
                LogLevel::Error,
                format!("Gagal membuka folder {}: {err}", dir.display()),
            );
        }
    }
}

fn count_occurrences(haystack: &str, needle: &str, case_sensitive: bool) -> usize {
    if needle.is_empty() {
        return 0;
    }
    if case_sensitive {
        haystack.matches(needle).count()
    } else {
        haystack.to_lowercase().matches(&needle.to_lowercase()).count()
    }
}

fn replace_occurrences(
    haystack: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    if needle.is_empty() {
        return (haystack.to_string(), 0);
    }
    if case_sensitive {
        let count = haystack.matches(needle).count();
        if count == 0 {
            return (haystack.to_string(), 0);
        }
        return (haystack.replace(needle, replacement), count);
    }

    // Unicode-safe case-insensitive replacement supporting multi-char lowercase expansions (e.g. 'İ').
    let needle_chars: Vec<char> = needle.to_lowercase().chars().collect();
    if needle_chars.is_empty() {
        return (haystack.to_string(), 0);
    }
    let hay_chars: Vec<char> = haystack.chars().collect();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0usize;
    let mut count = 0usize;
    while i < hay_chars.len() {
        let mut hay_pos = i;
        let mut need_pos = 0usize;
        let mut matched = true;
        while need_pos < needle_chars.len() {
            if hay_pos >= hay_chars.len() {
                matched = false;
                break;
            }
            for lc in hay_chars[hay_pos].to_lowercase() {
                if need_pos >= needle_chars.len() || lc != needle_chars[need_pos] {
                    matched = false;
                    break;
                }
                need_pos += 1;
            }
            if !matched {
                break;
            }
            hay_pos += 1;
        }
        if matched && need_pos == needle_chars.len() {
            out.push_str(replacement);
            i = hay_pos;
            count += 1;
            continue;
        }
        out.push(hay_chars[i]);
        i += 1;
    }
    (out, count)
}

fn row_matches_query(row: &TranslationRow, query_lower: &str) -> bool {
    row.source.to_lowercase().contains(query_lower)
        || row.target.to_lowercase().contains(query_lower)
        || row.index.to_string().contains(query_lower)
        || row.pointer_index.to_string().contains(query_lower)
}

struct LoadedGmdPair {
    doc: GmdDocument,
    sources: Vec<String>,
    targets: Vec<String>,
    loaded_from_txt: bool,
    source_from_bak: bool,
    extra_logs: Vec<CoreLog>,
}

/// Shared loader for a `.gmd` paired with optional `.gmd.bak` (Source) and `.txt` (Target).
fn load_gmd_pair_texts(
    gmd_path: &Path,
    prefer_gmd_over_txt: bool,
) -> Result<LoadedGmdPair, GmdError> {
    let doc = gmd_core::load_gmd_file(gmd_path)?;
    let mut extra_logs = Vec::new();

    let bak_path = backup_path_for(gmd_path);
    let (sources, source_from_bak) = if bak_path.exists() {
        match gmd_core::load_gmd_file(&bak_path) {
            Ok(bak_doc) if bak_doc.entries.len() == doc.entries.len() => (
                bak_doc.entries.into_iter().map(|e| e.text).collect(),
                true,
            ),
            _ => (doc.entries.iter().map(|e| e.text.clone()).collect(), false),
        }
    } else {
        (doc.entries.iter().map(|e| e.text.clone()).collect(), false)
    };

    let txt_path = default_txt_path(gmd_path);
    let (targets, loaded_from_txt) = if !prefer_gmd_over_txt && txt_path.exists() {
        match gmd_core::read_txt_file(&txt_path) {
            Ok(texts) if texts.len() == doc.entries.len() => (texts, true),
            Ok(texts) => {
                extra_logs.push(CoreLog::new(
                    LogLevel::Warning,
                    format!(
                        "{} ditemukan ({} baris) tetapi tidak cocok dengan {} pointer valid; menampilkan teks dari .gmd.",
                        file_name_display(&txt_path),
                        texts.len(),
                        doc.entries.len()
                    ),
                ));
                (doc.entries.iter().map(|e| e.text.clone()).collect(), false)
            }
            Err(_) => (doc.entries.iter().map(|e| e.text.clone()).collect(), false),
        }
    } else {
        if prefer_gmd_over_txt && txt_path.exists() {
            extra_logs.push(CoreLog::new(
                LogLevel::Info,
                format!(
                    "Menampilkan teks hasil Restore dari .gmd (file {} lama tidak dimuat otomatis).",
                    file_name_display(&txt_path)
                ),
            ));
        }
        (doc.entries.iter().map(|e| e.text.clone()).collect(), false)
    };

    Ok(LoadedGmdPair {
        doc,
        sources,
        targets,
        loaded_from_txt,
        source_from_bak,
        extra_logs,
    })
}

fn estimate_file_progress(
    gmd_path: &Path,
    confirmed_indices: Option<&[usize]>,
) -> (usize, usize, usize) {
    let Ok(pair) = load_gmd_pair_texts(gmd_path, false) else {
        return (0, 0, 0);
    };
    let warnings = pair
        .doc
        .entries
        .iter()
        .filter(|e| matches!(e.status, EntryStatus::DecodingError | EntryStatus::OutOfBounds))
        .count();

    let mut translatable = 0usize;
    let mut translated = 0usize;
    for (idx, (src, tgt)) in pair.sources.iter().zip(pair.targets.iter()).enumerate() {
        if !src.trim().is_empty() {
            translatable += 1;
            let confirmed = confirmed_indices.is_some_and(|list| list.contains(&idx));
            if tgt != src || confirmed {
                translated += 1;
            }
        }
    }
    (translatable, translated, warnings)
}

fn forward_core_logs(tx: &mpsc::Sender<WorkerEvent>, logs: &[CoreLog]) {
    for log in logs {
        let _ = tx.send(WorkerEvent::Log(log.level, log.message.clone()));
    }
}

pub fn file_name_display(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn open_folder_in_os(dir: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer").arg(dir).spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(dir).spawn()?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(dir).spawn()?;
        Ok(())
    }
}
