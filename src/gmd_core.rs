use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Offset where the 4-byte little-endian total pointer count is stored.
pub const POINTER_COUNT_OFFSET: usize = 20;
/// Offset where the pointer table begins (`total_pointers * 4` bytes).
pub const POINTER_TABLE_OFFSET: usize = 24;
/// Sentinel value for invalid/empty pointer slots that must be skipped.
pub const INVALID_POINTER: u32 = 0xFFFF_FFFF;
/// Fallback string emitted when a GMD string contains invalid UTF-8 bytes.
pub const DECODING_ERROR_PLACEHOLDER: &str = "<DECODING ERROR>";
/// Separator written after each entry in `.txt` files.
pub const TXT_ENTRY_SEPARATOR: &str = "[END]\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct CoreLog {
    pub level: LogLevel,
    pub message: String,
}

impl CoreLog {
    pub fn new(level: LogLevel, message: impl Into<String>) -> Self {
        Self {
            level,
            message: message.into(),
        }
    }
}

#[derive(Debug)]
pub enum GmdError {
    Io(std::io::Error),
    FileTooSmall {
        actual: usize,
        minimum: usize,
        context: &'static str,
    },
    PointerCountOverflow {
        pointer_count: u32,
    },
    TextBlockOutOfBounds {
        text_block_offset: usize,
        file_size: usize,
    },
    MissingTextFile(PathBuf),
    MissingBackupFile(PathBuf),
}

impl fmt::Display for GmdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GmdError::Io(err) => write!(f, "I/O error: {err}"),
            GmdError::FileTooSmall {
                actual,
                minimum,
                context,
            } => write!(
                f,
                "File terlalu kecil untuk {context}: ukuran {actual} byte, minimal {minimum} byte"
            ),
            GmdError::PointerCountOverflow { pointer_count } => write!(
                f,
                "Jumlah pointer tidak valid (overflow kalkulasi offset): {pointer_count}"
            ),
            GmdError::TextBlockOutOfBounds {
                text_block_offset,
                file_size,
            } => write!(
                f,
                "Offset blok teks ({text_block_offset}) melebihi ukuran file ({file_size} byte)"
            ),
            GmdError::MissingTextFile(path) => {
                write!(f, "File teks (.txt) tidak ditemukan: {}", path.display())
            }
            GmdError::MissingBackupFile(path) => {
                write!(f, "File backup (.gmd.bak) tidak ditemukan: {}", path.display())
            }
        }
    }
}

impl std::error::Error for GmdError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GmdError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for GmdError {
    fn from(value: std::io::Error) -> Self {
        GmdError::Io(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmdHeaderInfo {
    pub total_pointers: u32,
    pub valid_pointers: usize,
    pub invalid_pointers: usize,
    pub pointer_block_size: usize,
    pub text_block_offset: usize,
    pub stored_text_block_size: u32,
    pub file_size: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryStatus {
    Ok,
    DecodingError,
    OutOfBounds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmdEntry {
    /// 0-based sequential index among valid pointers.
    pub index: usize,
    /// Original slot index inside the GMD pointer table (0..total_pointers).
    pub pointer_index: usize,
    /// Offset relative to `text_block_offset`.
    pub relative_offset: u32,
    /// Absolute byte offset in the GMD file.
    pub absolute_offset: usize,
    /// Text formatted with `[BR]` for `\r\n` (ready for `.txt` export and quick UI editing).
    pub text: String,
    /// Extraction status.
    pub status: EntryStatus,
}

#[derive(Debug, Clone)]
pub struct GmdDocument {
    pub header: GmdHeaderInfo,
    pub entries: Vec<GmdEntry>,
    pub logs: Vec<CoreLog>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountValidation {
    pub valid_pointers: usize,
    pub text_count: usize,
}

impl CountValidation {
    pub fn matches(&self) -> bool {
        self.valid_pointers == self.text_count
    }
}

#[derive(Debug, Clone)]
pub struct RebuildOptions {
    pub create_backup: bool,
}

impl Default for RebuildOptions {
    fn default() -> Self {
        Self {
            create_backup: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RebuildReport {
    pub backup_path: Option<PathBuf>,
    pub valid_pointers: usize,
    pub texts_written: usize,
    pub pointers_updated: usize,
    pub final_file_size: usize,
    pub logs: Vec<CoreLog>,
}

#[derive(Debug, Clone)]
pub struct ExtractReport {
    pub txt_path: PathBuf,
    pub extracted_count: usize,
    pub decoding_errors: usize,
    pub logs: Vec<CoreLog>,
}

/// Returns the default `.txt` sibling path for a `.gmd` file (`foo.gmd` -> `foo.txt`).
pub fn default_txt_path(gmd_path: &Path) -> PathBuf {
    gmd_path.with_extension("txt")
}

/// Returns the backup path for a `.gmd` file (`foo.gmd` -> `foo.gmd.bak`).
pub fn backup_path_for(gmd_path: &Path) -> PathBuf {
    let mut os = gmd_path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

/// Converts raw binary `\r\n` line breaks into `[BR]` tags for `.txt` & editor display.
pub fn escape_br(raw: &str) -> String {
    raw.replace("\r\n", "[BR]")
}

/// Converts `[BR]` tags back into `\r\n` line breaks for binary GMD encoding.
pub fn unescape_br(escaped: &str) -> String {
    escaped.replace("[BR]", "\r\n")
}

/// Computes `28 + (total_pointers * 4)` safely without integer overflow.
pub fn compute_text_block_offset(total_pointers: u32) -> Result<(usize, usize), GmdError> {
    let pointer_block_size = (total_pointers as usize)
        .checked_mul(4)
        .ok_or(GmdError::PointerCountOverflow {
            pointer_count: total_pointers,
        })?;
    let text_block_offset =
        pointer_block_size
            .checked_add(28)
            .ok_or(GmdError::PointerCountOverflow {
                pointer_count: total_pointers,
            })?;
    Ok((pointer_block_size, text_block_offset))
}

fn read_u32_le(bytes: &[u8], offset: usize, context: &'static str) -> Result<u32, GmdError> {
    let end = offset.checked_add(4).ok_or(GmdError::FileTooSmall {
        actual: bytes.len(),
        minimum: usize::MAX,
        context,
    })?;
    if bytes.len() < end {
        return Err(GmdError::FileTooSmall {
            actual: bytes.len(),
            minimum: end,
            context,
        });
    }
    Ok(u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]))
}

/// Inspects the GMD header and pointer table without decoding all strings.
pub fn inspect_gmd_bytes(bytes: &[u8]) -> Result<GmdHeaderInfo, GmdError> {
    let total_pointers = read_u32_le(bytes, POINTER_COUNT_OFFSET, "header pointer count")?;
    let (pointer_block_size, text_block_offset) = compute_text_block_offset(total_pointers)?;

    if bytes.len() < text_block_offset {
        return Err(GmdError::TextBlockOutOfBounds {
            text_block_offset,
            file_size: bytes.len(),
        });
    }

    let mut valid_pointers = 0usize;
    let mut invalid_pointers = 0usize;

    for i in 0..(total_pointers as usize) {
        let ptr_offset = POINTER_TABLE_OFFSET + i * 4;
        let ptr_val = read_u32_le(bytes, ptr_offset, "pointer table entry")?;
        if ptr_val == INVALID_POINTER {
            invalid_pointers += 1;
        } else {
            valid_pointers += 1;
        }
    }

    let stored_text_block_size =
        read_u32_le(bytes, text_block_offset - 4, "text block size field")?;

    Ok(GmdHeaderInfo {
        total_pointers,
        valid_pointers,
        invalid_pointers,
        pointer_block_size,
        text_block_offset,
        stored_text_block_size,
        file_size: bytes.len(),
    })
}

/// Inspects a GMD file on disk.
pub fn inspect_gmd_file(gmd_path: &Path) -> Result<GmdHeaderInfo, GmdError> {
    let bytes = fs::read(gmd_path)?;
    inspect_gmd_bytes(&bytes)
}

/// Extracts all valid text entries from raw GMD bytes following the exact RE6 GMD layout.
pub fn extract_gmd_from_bytes(bytes: &[u8]) -> Result<GmdDocument, GmdError> {
    let mut logs = Vec::new();
    let header = inspect_gmd_bytes(bytes)?;

    logs.push(CoreLog::new(
        LogLevel::Info,
        format!(
            "Header: {} total pointer ({} valid, {} dilewati 0xFFFFFFFF), blok teks di offset {}",
            header.total_pointers,
            header.valid_pointers,
            header.invalid_pointers,
            header.text_block_offset
        ),
    ));

    let mut entries = Vec::with_capacity(header.valid_pointers);

    for pointer_index in 0..(header.total_pointers as usize) {
        let ptr_offset = POINTER_TABLE_OFFSET + pointer_index * 4;
        let ptr_val = read_u32_le(bytes, ptr_offset, "pointer table entry")?;
        if ptr_val == INVALID_POINTER {
            continue;
        }

        let seq_index = entries.len();
        let abs_offset = header.text_block_offset.checked_add(ptr_val as usize);

        if abs_offset.is_none_or(|off| off >= bytes.len()) {
            let display_off = abs_offset.unwrap_or(usize::MAX);
            logs.push(CoreLog::new(
                LogLevel::Warning,
                format!(
                    "Text[{seq_index:03}] (Ptr[{pointer_index:03}]): offset absolut {display_off} melewati EOF ({} byte)",
                    bytes.len()
                ),
            ));
            entries.push(GmdEntry {
                index: seq_index,
                pointer_index,
                relative_offset: ptr_val,
                absolute_offset: display_off,
                text: String::new(),
                status: EntryStatus::OutOfBounds,
            });
            continue;
        }
        let abs_offset = abs_offset.unwrap();

        let slice = &bytes[abs_offset..];
        let end_rel = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        let raw_bytes = &slice[..end_rel];

        let (escaped_text, status) = match std::str::from_utf8(raw_bytes) {
            Ok(decoded) => (escape_br(decoded), EntryStatus::Ok),
            Err(err) => {
                logs.push(CoreLog::new(
                    LogLevel::Warning,
                    format!(
                        "Text[{seq_index:03}] (Ptr[{pointer_index:03}] @ {abs_offset}) mengandung byte UTF-8 invalid ({err}); fallback ke {DECODING_ERROR_PLACEHOLDER}"
                    ),
                ));
                (
                    DECODING_ERROR_PLACEHOLDER.to_string(),
                    EntryStatus::DecodingError,
                )
            }
        };

        entries.push(GmdEntry {
            index: seq_index,
            pointer_index,
            relative_offset: ptr_val,
            absolute_offset: abs_offset,
            text: escaped_text,
            status,
        });
    }

    Ok(GmdDocument {
        header,
        entries,
        logs,
    })
}

/// Loads and parses a `.gmd` file from disk into a `GmdDocument` (for preview/editor).
pub fn load_gmd_file(gmd_path: &Path) -> Result<GmdDocument, GmdError> {
    let bytes = fs::read(gmd_path)?;
    extract_gmd_from_bytes(&bytes)
}

/// Serializes `[BR]`-escaped texts into the `.txt` format separated by `[END]\n`.
pub fn serialize_escaped_texts_to_txt(escaped_texts: &[String]) -> String {
    let mut out = String::new();
    for text in escaped_texts {
        // Ensure no raw `\r\n` slips through even if caller passed raw text.
        out.push_str(&escape_br(text));
        out.push_str(TXT_ENTRY_SEPARATOR);
    }
    out
}

/// Parses `.txt` content separated by `[END]\n` into `[BR]`-escaped entry strings.
/// Normalizes `\r\n` line endings from external Windows editors (matching Python universal newlines).
pub fn parse_escaped_texts_from_txt(content: &str) -> Vec<String> {
    // Strip optional UTF-8 BOM if saved by Windows Notepad.
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let normalized = content.replace("\r\n", "\n");
    let mut parts: Vec<String> = normalized
        .split(TXT_ENTRY_SEPARATOR)
        .map(|s| s.to_string())
        .collect();
    if parts.last().is_some_and(|s| s.is_empty()) {
        parts.pop();
    }
    parts
}

/// Reads and parses a `.txt` file from disk.
pub fn read_txt_file(txt_path: &Path) -> Result<Vec<String>, GmdError> {
    if !txt_path.exists() {
        return Err(GmdError::MissingTextFile(txt_path.to_path_buf()));
    }
    let content = fs::read_to_string(txt_path)?;
    Ok(parse_escaped_texts_from_txt(&content))
}

/// Writes `[BR]`-escaped texts to a `.txt` file atomically.
pub fn write_txt_file(txt_path: &Path, escaped_texts: &[String]) -> Result<(), GmdError> {
    let content = serialize_escaped_texts_to_txt(escaped_texts);
    atomic_write_bytes(txt_path, content.as_bytes())
}

/// Extracts a `.gmd` file and writes its companion `.txt` file.
pub fn extract_gmd_to_txt(
    gmd_path: &Path,
    txt_output_path: Option<&Path>,
) -> Result<ExtractReport, GmdError> {
    let mut doc = load_gmd_file(gmd_path)?;
    let txt_path = txt_output_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_txt_path(gmd_path));

    let escaped: Vec<String> = doc.entries.iter().map(|e| e.text.clone()).collect();
    let decoding_errors = doc
        .entries
        .iter()
        .filter(|e| e.status == EntryStatus::DecodingError)
        .count();

    write_txt_file(&txt_path, &escaped)?;

    doc.logs.push(CoreLog::new(
        LogLevel::Success,
        format!(
            "Berhasil ekstrak {} teks ke {}",
            doc.entries.len(),
            txt_path.display()
        ),
    ));

    Ok(ExtractReport {
        txt_path,
        extracted_count: doc.entries.len(),
        decoding_errors,
        logs: doc.logs,
    })
}

/// Validates whether a `.gmd` file's valid pointer count matches the incoming text count.
pub fn validate_rebuild_counts(
    gmd_path: &Path,
    text_count: usize,
) -> Result<CountValidation, GmdError> {
    let header = inspect_gmd_file(gmd_path)?;
    Ok(CountValidation {
        valid_pointers: header.valid_pointers,
        text_count,
    })
}

/// Output of an in-memory GMD rebuild: `(bytes, valid_pointers, updated_pointers, text_block_size, logs)`.
pub type RebuildBytesOutput = (Vec<u8>, usize, usize, u32, Vec<CoreLog>);

/// Pure in-memory GMD rebuilder: preserves header, rewrites text block from `text_block_offset`,
/// updates valid pointers (skipping `0xFFFFFFFF`), writes text block size at `text_block_offset - 4`,
/// and sets exact final length.
pub fn rebuild_gmd_bytes(
    original_bytes: &[u8],
    escaped_texts: &[String],
) -> Result<RebuildBytesOutput, GmdError> {
    let mut logs = Vec::new();
    let header = inspect_gmd_bytes(original_bytes)?;
    let text_block_offset = header.text_block_offset;

    // Copy header + pointer table + 4-byte text block size field verbatim.
    let mut out = Vec::with_capacity(original_bytes.len());
    out.extend_from_slice(&original_bytes[..text_block_offset]);

    // Write new text block and record relative offsets.
    let mut relative_offsets: Vec<u32> = Vec::with_capacity(escaped_texts.len());
    for text in escaped_texts {
        let rel_offset = out.len() - text_block_offset;
        let rel_u32 = u32::try_from(rel_offset).map_err(|_| {
            GmdError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Offset blok teks melebihi batas u32: {rel_offset}"),
            ))
        })?;
        relative_offsets.push(rel_u32);

        let raw_text = unescape_br(text);
        out.extend_from_slice(raw_text.as_bytes());
        out.push(0x00);
    }

    let total_size = out.len();
    let new_text_block_size = u32::try_from(total_size - text_block_offset).map_err(|_| {
        GmdError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Ukuran blok teks melebihi batas u32",
        ))
    })?;

    // Update valid pointers in pointer table (skip 0xFFFFFFFF).
    let mut text_idx = 0usize;
    for pointer_index in 0..(header.total_pointers as usize) {
        let ptr_pos = POINTER_TABLE_OFFSET + pointer_index * 4;
        let current_ptr = u32::from_le_bytes([
            out[ptr_pos],
            out[ptr_pos + 1],
            out[ptr_pos + 2],
            out[ptr_pos + 3],
        ]);
        if current_ptr == INVALID_POINTER {
            continue;
        }

        if text_idx < relative_offsets.len() {
            let new_bytes = relative_offsets[text_idx].to_le_bytes();
            out[ptr_pos..ptr_pos + 4].copy_from_slice(&new_bytes);
            text_idx += 1;
        } else {
            logs.push(CoreLog::new(
                LogLevel::Warning,
                format!(
                    "Jumlah teks ({}) lebih sedikit dari pointer valid ({}); pointer mulai indeks [{pointer_index:03}] tidak diubah.",
                    relative_offsets.len(),
                    header.valid_pointers
                ),
            ));
            break;
        }
    }

    if text_idx < relative_offsets.len() {
        logs.push(CoreLog::new(
            LogLevel::Warning,
            format!(
                "Jumlah teks ({}) lebih banyak dari pointer valid ({}); kelebihan teks tetap tertulis di blok teks tanpa pointer.",
                relative_offsets.len(),
                text_idx
            ),
        ));
    }

    // Write updated text block size at (text_block_offset - 4).
    let size_pos = text_block_offset - 4;
    out[size_pos..size_pos + 4].copy_from_slice(&new_text_block_size.to_le_bytes());

    logs.push(CoreLog::new(
        LogLevel::Info,
        format!(
            "Rebuild selesai: {text_idx}/{} pointer diperbarui, ukuran blok teks = {new_text_block_size} byte, ukuran file = {total_size} byte",
            header.valid_pointers
        ),
    ));

    Ok((out, header.valid_pointers, text_idx, new_text_block_size, logs))
}

/// Writes `data` to a sibling temporary file, syncs to disk, then atomically replaces `target`.
pub fn atomic_write_bytes(target: &Path, data: &[u8]) -> Result<(), GmdError> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output.gmd".to_string());

    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp_path = parent.join(format!(".{file_name}.{pid}.{nanos}.tmp"));

    let write_result = (|| -> std::io::Result<()> {
        let mut tmp_file = File::create(&temp_path)?;
        tmp_file.write_all(data)?;
        tmp_file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(GmdError::Io(err));
    }

    if let Err(err) = fs::rename(&temp_path, target) {
        let _ = fs::remove_file(&temp_path);
        return Err(GmdError::Io(err));
    }

    Ok(())
}

/// Rebuilds a `.gmd` file on disk using `[BR]`-escaped texts, with optional `.gmd.bak` backup and atomic replacement.
pub fn rebuild_gmd_file_from_texts(
    gmd_path: &Path,
    escaped_texts: &[String],
    options: &RebuildOptions,
) -> Result<RebuildReport, GmdError> {
    let original_bytes = fs::read(gmd_path)?;
    let (rebuilt_bytes, valid_pointers, pointers_updated, _text_block_size, mut logs) =
        rebuild_gmd_bytes(&original_bytes, escaped_texts)?;

    let mut backup_created = None;
    if options.create_backup {
        let bak_path = backup_path_for(gmd_path);
        if bak_path.exists() {
            logs.push(CoreLog::new(
                LogLevel::Info,
                format!(
                    "Backup asli sudah ada dan dipertahankan (tidak ditimpa): {}",
                    bak_path.display()
                ),
            ));
        } else {
            atomic_write_bytes(&bak_path, &original_bytes)?;
            logs.push(CoreLog::new(
                LogLevel::Info,
                format!("Backup asli disimpan di {}", bak_path.display()),
            ));
        }
        backup_created = Some(bak_path);
    }

    atomic_write_bytes(gmd_path, &rebuilt_bytes)?;
    logs.push(CoreLog::new(
        LogLevel::Success,
        format!("File GMD berhasil di-rebuild secara aman: {}", gmd_path.display()),
    ));

    Ok(RebuildReport {
        backup_path: backup_created,
        valid_pointers,
        texts_written: escaped_texts.len(),
        pointers_updated,
        final_file_size: rebuilt_bytes.len(),
        logs,
    })
}

/// Rebuilds a `.gmd` file on disk using its companion (or specified) `.txt` file.
pub fn rebuild_gmd_file_from_txt(
    gmd_path: &Path,
    txt_path: Option<&Path>,
    options: &RebuildOptions,
) -> Result<RebuildReport, GmdError> {
    let resolved_txt = txt_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_txt_path(gmd_path));
    let texts = read_txt_file(&resolved_txt)?;
    rebuild_gmd_file_from_texts(gmd_path, &texts, options)
}

/// Restores `<file>.gmd` from `<file>.gmd.bak` safely via atomic write.
pub fn restore_backup(gmd_path: &Path) -> Result<PathBuf, GmdError> {
    let bak_path = backup_path_for(gmd_path);
    if !bak_path.exists() {
        return Err(GmdError::MissingBackupFile(bak_path));
    }
    let mut bak_bytes = Vec::new();
    File::open(&bak_path)?.read_to_end(&mut bak_bytes)?;
    atomic_write_bytes(gmd_path, &bak_bytes)?;
    Ok(bak_path)
}

/// Collects all `.gmd` files inside `dir` (optionally recursive), sorted alphabetically.
pub fn collect_gmd_files(dir: &Path, recursive: bool) -> Result<Vec<PathBuf>, GmdError> {
    let mut result = Vec::new();
    collect_gmd_files_inner(dir, recursive, &mut result)?;
    result.sort();
    Ok(result)
}

fn collect_gmd_files_inner(
    dir: &Path,
    recursive: bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), GmdError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if recursive {
                collect_gmd_files_inner(&path, true, out)?;
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gmd"))
        {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a synthetic RE6-compatible GMD binary with optional `None` slots (0xFFFFFFFF).
    fn build_synthetic_gmd(slots: &[Option<&[u8]>]) -> Vec<u8> {
        let mut buf = Vec::new();
        // 20-byte GMD header prefix ("GMD\0" + dummy metadata)
        buf.extend_from_slice(b"GMD\0\x02\x00\x01\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08");
        assert_eq!(buf.len(), POINTER_COUNT_OFFSET);

        let total_pointers = slots.len() as u32;
        buf.extend_from_slice(&total_pointers.to_le_bytes());
        assert_eq!(buf.len(), POINTER_TABLE_OFFSET);

        let mut text_block = Vec::new();
        for slot in slots {
            match slot {
                Some(raw_bytes) => {
                    let rel = text_block.len() as u32;
                    buf.extend_from_slice(&rel.to_le_bytes());
                    text_block.extend_from_slice(raw_bytes);
                    text_block.push(0x00);
                }
                None => {
                    buf.extend_from_slice(&INVALID_POINTER.to_le_bytes());
                }
            }
        }

        let text_block_size = text_block.len() as u32;
        buf.extend_from_slice(&text_block_size.to_le_bytes());
        assert_eq!(buf.len(), 28 + (slots.len() * 4));
        buf.extend_from_slice(&text_block);
        buf
    }

    #[test]
    fn round_trip_extract_txt_rebuild_is_byte_identical() {
        let original = build_synthetic_gmd(&[
            Some("Leon S. Kennedy\r\nAgent DSO".as_bytes()),
            None, // 0xFFFFFFFF slot
            Some("Ada Wong — 日本語テスト".as_bytes()),
            Some(b""), // empty valid string
            None,      // another 0xFFFFFFFF slot
            Some("Baris 1\r\nBaris 2\r\nBaris 3".as_bytes()),
        ]);

        let doc = extract_gmd_from_bytes(&original).expect("extract should succeed");
        assert_eq!(doc.header.total_pointers, 6);
        assert_eq!(doc.header.valid_pointers, 4);
        assert_eq!(doc.header.invalid_pointers, 2);
        assert_eq!(doc.entries.len(), 4);
        assert_eq!(doc.entries[0].text, "Leon S. Kennedy[BR]Agent DSO");
        assert_eq!(doc.entries[0].pointer_index, 0);
        assert_eq!(doc.entries[1].text, "Ada Wong — 日本語テスト");
        assert_eq!(doc.entries[1].pointer_index, 2);
        assert_eq!(doc.entries[2].text, "");
        assert_eq!(doc.entries[3].text, "Baris 1[BR]Baris 2[BR]Baris 3");

        let escaped: Vec<String> = doc.entries.iter().map(|e| e.text.clone()).collect();
        let txt = serialize_escaped_texts_to_txt(&escaped);
        let parsed = parse_escaped_texts_from_txt(&txt);
        assert_eq!(parsed, escaped);

        let (rebuilt, valid_ptrs, updated, block_size, _logs) =
            rebuild_gmd_bytes(&original, &parsed).expect("rebuild should succeed");
        assert_eq!(valid_ptrs, 4);
        assert_eq!(updated, 4);
        assert_eq!(block_size as usize, original.len() - doc.header.text_block_offset);
        assert_eq!(rebuilt, original);
    }

    #[test]
    fn rebuild_updates_pointers_block_size_and_truncates_when_shorter() {
        let original = build_synthetic_gmd(&[
            Some("String sangat panjang pertama\r\ndengan banyak karakter".as_bytes()),
            None,
            Some("String sangat panjang kedua".as_bytes()),
        ]);

        let new_texts = vec!["A[BR]B".to_string(), "C".to_string()];
        let (rebuilt, valid_ptrs, updated, block_size, _logs) =
            rebuild_gmd_bytes(&original, &new_texts).expect("rebuild should succeed");

        assert_eq!(valid_ptrs, 2);
        assert_eq!(updated, 2);
        // "A\r\nB\0" (5 bytes) + "C\0" (2 bytes) = 7 bytes
        assert_eq!(block_size, 7);
        assert_eq!(rebuilt.len(), 28 + 3 * 4 + 7);
        assert!(rebuilt.len() < original.len());

        // Verify 0xFFFFFFFF slot remained intact
        let invalid_slot = read_u32_le(&rebuilt, POINTER_TABLE_OFFSET + 4, "slot 1").unwrap();
        assert_eq!(invalid_slot, INVALID_POINTER);

        // Verify re-extracting gives exact modified strings
        let doc2 = extract_gmd_from_bytes(&rebuilt).expect("re-extract should succeed");
        assert_eq!(doc2.header.stored_text_block_size, 7);
        assert_eq!(doc2.entries.len(), 2);
        assert_eq!(doc2.entries[0].text, "A[BR]B");
        assert_eq!(doc2.entries[1].text, "C");
    }

    #[test]
    fn invalid_utf8_falls_back_safely_with_warning_log() {
        let original = build_synthetic_gmd(&[
            Some(b"Valid UTF-8"),
            Some(&[0xFF, 0xFE, 0x80, 0x41]), // invalid UTF-8
        ]);

        let doc = extract_gmd_from_bytes(&original).expect("extract should not fail on invalid UTF-8");
        assert_eq!(doc.entries.len(), 2);
        assert_eq!(doc.entries[0].status, EntryStatus::Ok);
        assert_eq!(doc.entries[1].text, DECODING_ERROR_PLACEHOLDER);
        assert_eq!(doc.entries[1].status, EntryStatus::DecodingError);
        assert!(doc.logs.iter().any(|l| l.level == LogLevel::Warning));
    }

    #[test]
    fn parse_txt_supports_windows_crlf_and_bom() {
        let content = "\u{feff}Halo[BR]Dunia[END]\r\nTeks Kedua[END]\r\n";
        let parsed = parse_escaped_texts_from_txt(content);
        assert_eq!(parsed, vec!["Halo[BR]Dunia", "Teks Kedua"]);
    }

    #[test]
    fn disk_atomic_rebuild_backup_and_restore_round_trip() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("gmd_re6_test_{unique}"));
        fs::create_dir_all(&temp_dir).unwrap();

        let gmd_path = temp_dir.join("sample.gmd");
        let original = build_synthetic_gmd(&[
            Some(b"Original One"),
            None,
            Some(b"Original\r\nTwo"),
        ]);
        fs::write(&gmd_path, &original).unwrap();

        // Extract to .txt
        let extract_report = extract_gmd_to_txt(&gmd_path, None).unwrap();
        assert_eq!(extract_report.extracted_count, 2);
        assert!(extract_report.txt_path.exists());

        // Validate count mismatch detection
        let mismatch = validate_rebuild_counts(&gmd_path, 5).unwrap();
        assert!(!mismatch.matches());
        assert_eq!(mismatch.valid_pointers, 2);

        // Modify .txt and rebuild with backup enabled
        let modified = vec!["Edited One".to_string(), "Edited[BR]Two".to_string()];
        write_txt_file(&extract_report.txt_path, &modified).unwrap();

        let rebuild_report =
            rebuild_gmd_file_from_txt(&gmd_path, None, &RebuildOptions { create_backup: true })
                .unwrap();
        assert!(rebuild_report.backup_path.is_some());
        assert!(backup_path_for(&gmd_path).exists());

        // Verify updated GMD
        let doc_after = load_gmd_file(&gmd_path).unwrap();
        assert_eq!(doc_after.entries[0].text, "Edited One");
        assert_eq!(doc_after.entries[1].text, "Edited[BR]Two");

        // Rebuild a second time with Backup still enabled: must NOT overwrite original .gmd.bak!
        let second_edit = vec!["Second Edit".to_string(), "Second[BR]Two".to_string()];
        rebuild_gmd_file_from_texts(
            &gmd_path,
            &second_edit,
            &RebuildOptions { create_backup: true },
        )
        .unwrap();
        let doc_second = load_gmd_file(&gmd_path).unwrap();
        assert_eq!(doc_second.entries[0].text, "Second Edit");

        // Restore backup and verify ORIGINAL (pre-first-rebuild) bytes returned
        restore_backup(&gmd_path).unwrap();
        let restored_bytes = fs::read(&gmd_path).unwrap();
        assert_eq!(restored_bytes, original);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn rebuild_logs_warnings_when_text_count_mismatches_valid_pointers() {
        let original = build_synthetic_gmd(&[Some(b"One"), None, Some(b"Two")]);

        // Fewer texts than valid pointers
        let (_rebuilt_less, valid_ptrs, updated, _block_size, logs_less) =
            rebuild_gmd_bytes(&original, &["OnlyOne".to_string()]).unwrap();
        assert_eq!(valid_ptrs, 2);
        assert_eq!(updated, 1);
        assert!(logs_less.iter().any(|l| l.level == LogLevel::Warning));

        // More texts than valid pointers
        let (_rebuilt_more, valid_ptrs, updated, _block_size, logs_more) = rebuild_gmd_bytes(
            &original,
            &["A".to_string(), "B".to_string(), "Extra".to_string()],
        )
        .unwrap();
        assert_eq!(valid_ptrs, 2);
        assert_eq!(updated, 2);
        assert!(logs_more.iter().any(|l| l.level == LogLevel::Warning));
    }

    #[test]
    fn pointer_at_exact_eof_is_flagged_out_of_bounds() {
        let mut bytes = build_synthetic_gmd(&[Some(b"Hello")]);
        // Overwrite pointer 0 with relative offset == text_block.len() (points exactly at EOF)
        let eof_rel = (bytes.len() - (28 + 4)) as u32;
        bytes[POINTER_TABLE_OFFSET..POINTER_TABLE_OFFSET + 4]
            .copy_from_slice(&eof_rel.to_le_bytes());

        let doc = extract_gmd_from_bytes(&bytes).expect("extract should succeed with OOB warning");
        assert_eq!(doc.entries.len(), 1);
        assert_eq!(doc.entries[0].status, EntryStatus::OutOfBounds);
        assert!(doc.logs.iter().any(|l| l.level == LogLevel::Warning));
    }
}
