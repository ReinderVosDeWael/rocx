//! Scalar edits and source-to-draft comparisons for one bound paragraph.

/// Replace the half-open scalar range `start..end` in working text.
pub(super) fn replace_scalar_range(
    text: &str,
    start: u32,
    end: u32,
    replacement: &str,
) -> Result<String, String> {
    if start > end {
        return Err("scalar range is reversed".into());
    }

    let mut boundaries = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(text.len()));
    let out_of_bounds = || "scalar range is out of bounds".to_owned();
    let start_byte = boundaries.nth(start as usize).ok_or_else(out_of_bounds)?;
    let end_byte = if start == end {
        start_byte
    } else {
        boundaries
            .nth((end - start - 1) as usize)
            .ok_or_else(out_of_bounds)?
    };

    let mut edited =
        String::with_capacity(text.len() - (end_byte - start_byte) + replacement.len());
    edited.push_str(&text[..start_byte]);
    edited.push_str(replacement);
    edited.push_str(&text[end_byte..]);
    Ok(edited)
}

/// Find the smallest half-open source scalar range and its replacement in the
/// draft. Trim the common prefix first so the suffix cannot overlap it.
pub(super) fn changed_span<'draft>(
    original: &str,
    draft: &'draft str,
) -> Option<(usize, usize, &'draft str)> {
    let mut start = 0;
    let mut prefix_bytes = 0;
    for (source, edited) in original.chars().zip(draft.chars()) {
        if source != edited {
            break;
        }
        start += 1;
        prefix_bytes += source.len_utf8();
    }

    let original = &original[prefix_bytes..];
    let draft = &draft[prefix_bytes..];
    if original.is_empty() && draft.is_empty() {
        return None;
    }

    let mut suffix_bytes = 0;
    for (source, edited) in original.chars().rev().zip(draft.chars().rev()) {
        if source != edited {
            break;
        }
        suffix_bytes += source.len_utf8();
    }

    let end = start + original[..original.len() - suffix_bytes].chars().count();
    Some((start, end, &draft[..draft.len() - suffix_bytes]))
}

#[cfg(test)]
mod tests {
    use super::{changed_span, replace_scalar_range};

    #[test]
    fn replaces_in_scalar_coordinates_without_normalizing() {
        let text = "é😀e\u{301}界";
        assert_eq!(
            replace_scalar_range(text, 1, 2, "🦀").unwrap(),
            "é🦀e\u{301}界"
        );
        assert_eq!(replace_scalar_range(text, 3, 4, "").unwrap(), "é😀e界");
        assert_eq!(
            replace_scalar_range(text, 2, 2, "ß").unwrap(),
            "é😀ße\u{301}界"
        );
    }

    #[test]
    fn handles_paragraph_boundaries() {
        assert_eq!(replace_scalar_range("🦀", 0, 0, "é").unwrap(), "é🦀");
        assert_eq!(replace_scalar_range("🦀", 1, 1, "é").unwrap(), "🦀é");
        assert_eq!(replace_scalar_range("🦀", 0, 1, "").unwrap(), "");
        assert_eq!(replace_scalar_range("", 0, 0, "é").unwrap(), "é");
        assert_eq!(replace_scalar_range("", 0, 0, "").unwrap(), "");
    }

    #[test]
    fn rejects_reversed_and_out_of_bounds_ranges() {
        assert!(replace_scalar_range("é🦀", 2, 1, "x").is_err());
        assert!(replace_scalar_range("é🦀", 1, 3, "x").is_err());
        assert!(replace_scalar_range("é🦀", 3, 3, "x").is_err());
        assert!(replace_scalar_range("", 0, 1, "x").is_err());
    }

    #[test]
    fn returns_no_span_for_identical_text() {
        assert_eq!(changed_span("", ""), None);
        assert_eq!(changed_span("😀e\u{301}界", "😀e\u{301}界"), None);
    }

    #[test]
    fn returns_minimal_scalar_spans_and_round_trips() {
        for (original, draft, expected) in [
            ("é🐱界", "é🐈‍⬛界", (1, 2, "🐈‍⬛")),
            ("e\u{301}", "é", (0, 2, "é")),
            ("é界", "é😀界", (1, 1, "😀")),
            ("é😀界", "é界", (1, 2, "")),
            ("", "😀", (0, 0, "😀")),
            ("😀", "", (0, 1, "")),
            ("😀😀", "😀😀😀", (2, 2, "😀")),
            ("aéé", "aé", (2, 3, "")),
            ("aéxb", "a界xy", (1, 4, "界xy")),
        ] {
            let (start, end, replacement) = changed_span(original, draft).unwrap();
            assert_eq!(
                (start, end, replacement),
                expected,
                "{original:?} -> {draft:?}"
            );
            assert_eq!(
                replace_scalar_range(original, start as u32, end as u32, replacement).unwrap(),
                draft
            );
        }
    }
}
