use std::collections::BTreeMap;

use crate::gmd_core::{EntryStatus, DECODING_ERROR_PLACEHOLDER};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSpan {
    pub start: usize,
    pub end: usize,
    pub token: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagDiff {
    /// Distinct tags present in Source in first-appearance order: `(token, source_count, target_count)`.
    pub source_summary: Vec<(String, usize, usize)>,
    /// Tags present in Source with fewer occurrences in Target: `(token, missing_count)`.
    pub missing: Vec<(String, usize)>,
    /// Tags present in Target that are absent from Source (altered) or exceed Source count (extra).
    pub extra_or_altered: Vec<(String, usize)>,
}

#[cfg(test)]
impl TagDiff {
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty() && self.extra_or_altered.is_empty()
    }
}

/// Scans dialogue text for RE6 control/markup tags: `[BR]`, `<...>`, `{...}`, `[...]`, and printf specs (`%s`, `%d`, etc.).
/// Rejects nested openers, leading/trailing whitespace inside delimiters, and `%` immediately after a digit (e.g. `100%-damage`).
pub fn scan_inline_tags(text: &str) -> Vec<TagSpan> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        if text[i..].starts_with("[BR]") {
            spans.push(TagSpan {
                start: i,
                end: i + 4,
                token: "[BR]".to_string(),
            });
            i += 4;
            continue;
        }

        if let Some((open, close, max_len)) = match bytes[i] {
            b'<' => Some(('<', '>', 48usize)),
            b'{' => Some(('{', '}', 32usize)),
            b'[' => Some(('[', ']', 32usize)),
            _ => None,
        } {
            if let Some(rel_end) = text[i + 1..].find(close) {
                let inner = &text[i + 1..i + 1 + rel_end];
                let trimmed_edges = inner
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace())
                    && inner
                        .chars()
                        .next_back()
                        .is_some_and(|c| !c.is_whitespace());
                let valid = !inner.is_empty()
                    && rel_end < max_len
                    && trimmed_edges
                    && !inner.contains('\n')
                    && !inner.contains('\r')
                    && !inner.contains(open);
                if valid {
                    let end = i + rel_end + 2;
                    spans.push(TagSpan {
                        start: i,
                        end,
                        token: text[i..end].to_string(),
                    });
                    i = end;
                    continue;
                }
            }
        }

        if bytes[i] == b'%'
            && i + 1 < bytes.len()
            && (i == 0 || !bytes[i - 1].is_ascii_digit())
        {
            let mut j = i + 1;
            while j < bytes.len()
                && (bytes[j].is_ascii_digit() || bytes[j] == b'.' || bytes[j] == b'-')
            {
                j += 1;
            }
            if j < bytes.len()
                && matches!(bytes[j], b's' | b'd' | b'u' | b'f' | b'x' | b'X' | b'c')
            {
                spans.push(TagSpan {
                    start: i,
                    end: j + 1,
                    token: text[i..=j].to_string(),
                });
                i = j + 1;
                continue;
            }
        }

        let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }

    spans
}

/// Counts occurrences of each inline tag token in `text`.
pub fn count_inline_tags(text: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for span in scan_inline_tags(text) {
        *counts.entry(span.token).or_insert(0) += 1;
    }
    counts
}

/// Compares inline control/markup tags between `source` and `target` to detect missing, altered, or extra tags.
pub fn compare_inline_tags(source: &str, target: &str) -> TagDiff {
    let src_spans = scan_inline_tags(source);
    let tgt_spans = scan_inline_tags(target);

    let mut src_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut src_order: Vec<String> = Vec::new();
    for span in &src_spans {
        if span.token == DECODING_ERROR_PLACEHOLDER {
            continue;
        }
        let entry = src_counts.entry(span.token.clone()).or_insert(0);
        if *entry == 0 {
            src_order.push(span.token.clone());
        }
        *entry += 1;
    }

    let mut tgt_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut tgt_order: Vec<String> = Vec::new();
    for span in &tgt_spans {
        if span.token == DECODING_ERROR_PLACEHOLDER {
            continue;
        }
        let entry = tgt_counts.entry(span.token.clone()).or_insert(0);
        if *entry == 0 {
            tgt_order.push(span.token.clone());
        }
        *entry += 1;
    }

    let mut source_summary = Vec::with_capacity(src_order.len());
    let mut missing = Vec::new();
    for tok in &src_order {
        let sc = *src_counts.get(tok).unwrap_or(&0);
        let tc = *tgt_counts.get(tok).unwrap_or(&0);
        source_summary.push((tok.clone(), sc, tc));
        if tc < sc {
            missing.push((tok.clone(), sc - tc));
        }
    }

    let mut extra_or_altered = Vec::new();
    for tok in &tgt_order {
        let sc = *src_counts.get(tok).unwrap_or(&0);
        let tc = *tgt_counts.get(tok).unwrap_or(&0);
        if tc > sc {
            extra_or_altered.push((tok.clone(), tc - sc));
        }
    }

    TagDiff {
        source_summary,
        missing,
        extra_or_altered,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QaSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaIssue {
    pub severity: QaSeverity,
    pub code: &'static str,
    pub message: String,
}

/// Lightweight inline QA check for a single translation row.
/// Returns empty `Vec` when the row is clean so the UI stays noise-free.
pub fn evaluate_row_qa(
    source: &str,
    target: &str,
    raw_status: EntryStatus,
    is_edited: bool,
) -> Vec<QaIssue> {
    let mut issues = Vec::new();

    // Flag UTF8 error only while target still holds <DECODING ERROR> or remains unfixed.
    if target.contains(DECODING_ERROR_PLACEHOLDER)
        || (raw_status == EntryStatus::DecodingError && !is_edited)
    {
        issues.push(QaIssue {
            severity: QaSeverity::Error,
            code: "UTF8",
            message: "Invalid UTF-8 bytes (<DECODING ERROR>). Review or fix the text.".to_string(),
        });
    }

    if target.contains('\n') || target.contains('\r') || target.contains("[END]") {
        issues.push(QaIssue {
            severity: QaSeverity::Error,
            code: "FMT",
            message: "Target contains a raw newline or [END] tag. Use [BR] for line breaks."
                .to_string(),
        });
    }

    if raw_status == EntryStatus::OutOfBounds {
        issues.push(QaIssue {
            severity: QaSeverity::Error,
            code: "OOB",
            message: "Pointer offset exceeds end of file (Out of Bounds).".to_string(),
        });
    }

    // Unexpected empty target when source has non-whitespace text
    if !source.trim().is_empty() && target.trim().is_empty() {
        issues.push(QaIssue {
            severity: QaSeverity::Warning,
            code: "EMPTY",
            message: "Target is empty while Source contains text.".to_string(),
        });
    }

    // Check [BR] and all other inline markup/control tags for missing, altered, or extra tags
    let tag_diff = compare_inline_tags(source, target);
    let src_br = source.matches("[BR]").count();
    let tgt_br = target.matches("[BR]").count();
    if src_br != tgt_br {
        let msg = if tgt_br < src_br {
            format!("Missing [BR] tag: Source has {src_br}, Target has {tgt_br}.")
        } else {
            format!("Extra [BR] tag: Source has {src_br}, Target has {tgt_br}.")
        };
        issues.push(QaIssue {
            severity: QaSeverity::Warning,
            code: "BR",
            message: msg,
        });
    }

    let non_br_missing: Vec<String> = tag_diff
        .missing
        .iter()
        .filter(|(tok, _)| tok != "[BR]")
        .map(|(tok, n)| if *n > 1 { format!("{tok} x{n}") } else { tok.clone() })
        .collect();
    let non_br_extra: Vec<String> = tag_diff
        .extra_or_altered
        .iter()
        .filter(|(tok, _)| tok != "[BR]" && tok != "[END]")
        .map(|(tok, n)| if *n > 1 { format!("{tok} x{n}") } else { tok.clone() })
        .collect();

    if !non_br_missing.is_empty() || !non_br_extra.is_empty() {
        let mut parts = Vec::new();
        if !non_br_missing.is_empty() {
            parts.push(format!("missing: {}", non_br_missing.join(", ")));
        }
        if !non_br_extra.is_empty() {
            parts.push(format!("altered/extra: {}", non_br_extra.join(", ")));
        }
        issues.push(QaIssue {
            severity: QaSeverity::Warning,
            code: "TAG",
            message: format!("Inline tag mismatch ({}).", parts.join("; ")),
        });
    }

    issues
}

/// Returns highest severity among QA issues, if any.
pub fn max_severity(issues: &[QaIssue]) -> Option<QaSeverity> {
    if issues.iter().any(|i| i.severity == QaSeverity::Error) {
        Some(QaSeverity::Error)
    } else if !issues.is_empty() {
        Some(QaSeverity::Warning)
    } else {
        None
    }
}

/// Exports bilingual CSV (`index,ptr,source,target`) with RFC 4180 quoting.
pub fn export_bilingual_csv(rows: &[(usize, usize, &str, &str)]) -> String {
    let mut out = String::from("index,ptr,source,target\n");
    for (idx, ptr, src, tgt) in rows {
        out.push_str(&format!(
            "{idx},{ptr},{},{}\n",
            csv_escape(src),
            csv_escape(tgt)
        ));
    }
    out
}

/// Parses bilingual CSV (`index,ptr,source,target`) and returns `(index, target)` pairs.
pub fn parse_bilingual_csv_targets(content: &str) -> Vec<(usize, String)> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut results = Vec::new();
    let records = parse_csv_records(content);
    for (row_num, cols) in records.into_iter().enumerate() {
        if row_num == 0 && cols.first().is_some_and(|c| c.eq_ignore_ascii_case("index")) {
            continue;
        }
        if cols.len() >= 4 {
            if let Ok(idx) = cols[0].trim().parse::<usize>() {
                results.push((idx, cols[3].clone()));
            }
        } else if cols.len() == 2 {
            if let Ok(idx) = cols[0].trim().parse::<usize>() {
                results.push((idx, cols[1].clone()));
            }
        }
    }
    results
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn parse_csv_records(input: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => in_quotes = true,
                '"' => field.push('"'),
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    if !row.iter().all(|c| c.is_empty()) {
                        records.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if !row.iter().all(|c| c.is_empty()) {
                        records.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => field.push(ch),
            }
        }
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        records.push(row);
    }

    records
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa_flags_missing_br_empty_and_decoding_error_cleanly() {
        // Clean row -> zero issues
        let clean = evaluate_row_qa(
            "Leon joined DSO.[BR]Watch out!",
            "Leon bergabung dengan DSO.[BR]Hati-hati!",
            EntryStatus::Ok,
            true,
        );
        assert!(clean.is_empty());

        // Missing [BR]
        let issues = evaluate_row_qa(
            "Leon joined DSO.[BR]Watch out!",
            "Leon bergabung dengan DSO. Hati-hati!",
            EntryStatus::Ok,
            true,
        );
        assert!(issues.iter().any(|i| i.code == "BR"));

        // Unexpected empty target
        let empty = evaluate_row_qa("Hello", "   ", EntryStatus::Ok, true);
        assert!(empty.iter().any(|i| i.code == "EMPTY"));

        // Decoding error
        let err = evaluate_row_qa(
            DECODING_ERROR_PLACEHOLDER,
            DECODING_ERROR_PLACEHOLDER,
            EntryStatus::DecodingError,
            false,
        );
        assert_eq!(max_severity(&err), Some(QaSeverity::Error));
    }

    #[test]
    fn utf8_error_clears_when_target_fixed_and_raw_newline_flagged() {
        // Fixing target clears UTF8 error even when locked source still holds <DECODING ERROR>
        let fixed = evaluate_row_qa(
            DECODING_ERROR_PLACEHOLDER,
            "Teks valid UTF-8",
            EntryStatus::DecodingError,
            true,
        );
        assert!(fixed.is_empty());

        // Raw newline or [END] in target triggers FMT error
        let raw_nl = evaluate_row_qa("Line 1", "Baris 1\nBaris 2", EntryStatus::Ok, true);
        assert!(raw_nl.iter().any(|i| i.code == "FMT"));
        let end_tag = evaluate_row_qa("Line 1", "Baris 1[END]", EntryStatus::Ok, true);
        assert!(end_tag.iter().any(|i| i.code == "FMT"));
    }

    #[test]
    fn bilingual_csv_round_trip_handles_quotes_and_commas() {
        let csv = export_bilingual_csv(&[
            (0, 0, "Hello, \"Leon\"[BR]Go!", "Halo, \"Leon\"[BR]Maju!"),
            (1, 3, "Use Green Herb", "Gunakan Herbal Hijau"),
        ]);
        let parsed = parse_bilingual_csv_targets(&csv);
        assert_eq!(
            parsed,
            vec![
                (0, "Halo, \"Leon\"[BR]Maju!".to_string()),
                (1, "Gunakan Herbal Hijau".to_string()),
            ]
        );
    }

    #[test]
    fn csv_parser_handles_mid_field_quote_without_corrupting_next_row() {
        let csv = "\u{feff}index,ptr,source,target\n0,0,He said \"run,Dia bilang \"lari\n1,1,Stop!,Berhenti!\n";
        let parsed = parse_bilingual_csv_targets(csv);
        assert_eq!(
            parsed,
            vec![
                (0, "Dia bilang \"lari".to_string()),
                (1, "Berhenti!".to_string()),
            ]
        );
    }

    #[test]
    fn inline_tag_diff_flags_missing_altered_and_extra_tags() {
        // Matching tags -> clean
        let diff_ok = compare_inline_tags(
            "<COLOR RED>Press {0}[BR]HP: %d",
            "<COLOR RED>Tekan {0}[BR]HP: %d",
        );
        assert!(diff_ok.is_clean());

        // Missing {0}, altered <COLOR RED> -> <COLOR BLUE>, extra [BR]
        let diff_bad = compare_inline_tags(
            "<COLOR RED>Press {0}[BR]HP: %d",
            "<COLOR BLUE>Tekan[BR][BR]HP: %d",
        );
        assert!(!diff_bad.is_clean());
        assert!(diff_bad.missing.iter().any(|(t, _)| t == "{0}"));
        assert!(diff_bad.missing.iter().any(|(t, _)| t == "<COLOR RED>"));
        assert!(diff_bad
            .extra_or_altered
            .iter()
            .any(|(t, _)| t == "<COLOR BLUE>"));
        assert!(diff_bad.extra_or_altered.iter().any(|(t, _)| t == "[BR]"));

        let qa = evaluate_row_qa(
            "<COLOR RED>Press {0}[BR]HP: %d",
            "<COLOR BLUE>Tekan[BR][BR]HP: %d",
            EntryStatus::Ok,
            true,
        );
        assert!(qa.iter().any(|i| i.code == "BR"));
        assert!(qa.iter().any(|i| i.code == "TAG"));
    }

    #[test]
    fn scan_inline_tags_ignores_prose_comparisons_nested_openers_and_percent_after_digits() {
        // Plain prose comparisons & percentage-hyphen must NOT trigger false tags
        assert!(scan_inline_tags("1 < 2 and 3 > 2").is_empty());
        assert!(scan_inline_tags("Deals 100%-damage to J'avo").is_empty());

        // Stray `<` before a real `<ICON>` must still parse `<ICON>` cleanly
        let spans = scan_inline_tags("< 5 <ICON>");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].token, "<ICON>");

        // Real printf specifiers still parse cleanly
        let fmt_spans = scan_inline_tags("Score: %02d (%s)");
        assert_eq!(fmt_spans.len(), 2);
        assert_eq!(fmt_spans[0].token, "%02d");
        assert_eq!(fmt_spans[1].token, "%s");
    }
}
