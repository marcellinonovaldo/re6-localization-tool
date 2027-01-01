# RE6 Localization Tool

Desktop CAT (Computer-Assisted Translation) & binary `.gmd` Extract/Rebuilder suite for **Resident Evil 6**, built with **Rust** and **eframe/egui** (zero external runtime DLLs on Windows).

**Created by:** Marcellino Novaldo (`misasajin`)

![RE6 Localization Tool UI](docs/screenshot.png)

## Features

- **100% RE6 `.gmd` Binary Fidelity (`src/gmd_core.rs`)**
  - Reads total pointer count (`u32` little-endian) at offset `20`, pointer table at offset `24` (`N * 4` bytes), skips `0xFFFFFFFF` slots, and reads/writes null-terminated UTF-8 text blocks starting at offset `28 + (N * 4)`.
  - Converts `\r\n` <-> `[BR]` and exports/imports `.txt` with `[END]\n` entry separators (supports LF, Windows CRLF, and UTF-8 BOM).
  - Safe invalid UTF-8 handling (`<DECODING ERROR>` fallback + warning log).
  - **Atomic Safe Rebuild**: writes to sibling temporary file + `sync_all()` + atomic rename, preserves the original `.gmd.bak` backup (never overwritten by subsequent rebuilds), and validates pointer vs text counts before overwriting.
- **3-Pane CAT Desktop Studio (`src/ui/`)**
  - **Desktop Menu Bar & Grouped Toolbar** (`File`, `Open`, `Edit`, `Import & Export`, `View`, `Log`, `About`) in Dark Mode with **Save Project (.GMD)** / **Save Project As (.GMD)**, Patch vs Edit/QA action grouping, and **UI Language** switcher (`English` default / `Bahasa Indonesia`) inside `View`.
  - **Collapsible Project Explorer**: lists `.gmd` files, per-file translation progress `%`, dirty/synced indicators, recursive folder scanning, and batch actions (`Extract All`, `Rebuild`).
  - **Responsive Translation Table**: crisp native monospace rendering for `IDX`, `PTR`, `SOURCE`, and `TARGET`, high-contrast inline tag chips (distinct Source vs Target, flagging altered/extra tags), warning-only `QA` badges, and O(1) cached search/filtering.
  - **Fixed Right Inspector & Editor**: locked Source view + live Target Editor with character/line counters, length delta vs Source, quick row tag-insert buttons, automatic `Enter` -> `[BR]` conversion, per-row isolated cursor/undo history, and collapsible **Inline QA** panel.
- **Localization Workflow Tools**
  - **Find & Replace (`Ctrl+H`)**: search and replace across Target entries (case-sensitive / case-insensitive).
  - **Import & Export**: extract/export/import `.txt`, export/import bilingual `.csv`, and batch `.gmd` rebuild/restore.

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Up` / `Down` or `Alt+Up` / `Alt+Down` | Navigate table rows |
| `Enter` or `Ctrl+E` | Focus Target Editor |
| `Ctrl+Enter` | Confirm row & jump to next untranslated |
| `Ctrl+B` | Insert `[BR]` at cursor |
| `Alt+R` | Revert active Target to Source |
| `Ctrl+S` | Save Project (`.GMD`) |
| `Ctrl+F` | Focus table search |
| `Ctrl+H` | Open Find & Replace modal |
| `Ctrl+1` / `2` / `3` / `4` | Quick filter: All / Untranslated / Edited / Warning |
| `Ctrl+\` | Toggle Project Explorer |
| `Ctrl+L` | Toggle Log Drawer |
| `Escape` | Close active modal |

## Project Structure

```text
src/
├── main.rs            # Entry point (centered 1360x840 desktop window, crash logger with %TEMP% fallback)
├── gmd_core.rs        # RE6 .gmd binary parser, rebuilder, atomic I/O, backup/restore
├── i18n.rs            # English (default) & Bahasa Indonesia UI language switcher
├── qa.rs              # Inline tag scanner/diff, Inline QA checks, bilingual CSV I/O
├── state.rs           # Application state, row cache, Find & Replace, background worker (mpsc)
├── theme.rs           # Dark CAT studio palette, crisp system fonts, inline tag chip highlighters
└── ui/
    ├── mod.rs         # StudioApp, shortcuts, confirmation/Find & Replace/About modals
    ├── top_bar.rs     # Desktop menu bar, grouped File/Patch vs Edit/QA toolbar, UI language
    ├── explorer.rs    # Collapsible Project Explorer + batch footer
    ├── table.rs       # Full-width responsive side-by-side translation table
    ├── inspector.rs   # Fixed right Inspector with stats/delta, row tag chips & Inline QA
    └── status_bar.rs  # 3-segment file telemetry status bar + collapsible Log Drawer
```

## Build & Run

```powershell
# Run unit & headless UI tests
cargo test

# Run in release mode
cargo run --release

# Build standalone portable Windows executable
cargo build --release
# Output: target\release\re6-localization-tool.exe
```

Release builds use `windows_subsystem = "windows"`, LTO, and symbol stripping, producing a single portable `.exe` with zero external MinGW or VC++ Redistributable DLL dependencies.

## Download, Security & Verification

Pre-built Windows x64 binaries are built automatically from this open-source repository via GitHub Actions (`.github/workflows/release.yml`) and published on [GitHub Releases](https://github.com/marcellinonovaldo/re6-localization-tool/releases) as `re6-localization-tool-v<version>-win64.zip` together with a `.sha256` checksum file.

- **VirusTotal Scan Report (`v1.0.0` `re6-localization-tool.exe`):** [View full VirusTotal report](https://www.virustotal.com/gui/file/5e495f76d21a67b824b01a533e22130c53aaa8d66f7f8eff5cdb3dfc68a418de)
- **Official `v1.0.0` SHA-256 Checksums:**
  - `re6-localization-tool-v1.0.0-win64.zip`: `2c8387a56dcd5025dda7b97813ff3d1ee4e10c8dbc024cbf9860fa52417b6f17`
  - `re6-localization-tool.exe`: `5e495f76d21a67b824b01a533e22130c53aaa8d66f7f8eff5cdb3dfc68a418de`

To verify the downloaded archive or executable on Windows PowerShell:

```powershell
Get-FileHash .\re6-localization-tool-v1.0.0-win64.zip -Algorithm SHA256
Get-FileHash .\re6-localization-tool.exe -Algorithm SHA256
```

*Note on antivirus & SmartScreen false positives:* Because open-source Rust Windows binaries compiled without a paid Authenticode certificate (especially with `lto` and `strip`) can occasionally trigger generic machine-learning heuristic detections on VirusTotal (such as `Trojan:Win32/Wacatac.B!ml`) or a Windows SmartScreen "Unknown publisher" prompt, please note these are **false positives**.
- The `v1.0.0` executable has been submitted to **Microsoft Security Intelligence** for official false-positive verification (**Submission ID:** `1ddd6dc8-4920-45ac-a391-ee2f63f8e257`, status: *In progress* — current Microsoft Cloud/Client check already reports `No malware detected`).
- Every release binary is compiled transparently from this public source code by GitHub Actions (`.github/workflows/release.yml`), and you can always inspect the source or compile it yourself with `cargo build --release`.

## Disclaimer

This repository contains **no copyrighted Capcom or Resident Evil 6 game files or assets**. Users must supply their own legitimately owned `.gmd` files.

## License & Credits

Licensed under the [MIT License](LICENSE).  
Created by **Marcellino Novaldo** (`misasajin`). Built with Rust + egui/eframe.
