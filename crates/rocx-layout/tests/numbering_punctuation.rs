use rocx_layout::LayoutSession;

#[test]
fn current_counter_punctuation_preserves_ancestor_formats_and_guards_other_patterns() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-numbering-punctuation-current.docx"
        ))
        .unwrap();
    let g = opened.geometry();
    let label = |paragraph| {
        (0..g.rows.len())
            .flat_map(|page| g.page_list_labels(page).unwrap())
            .find(|label| label.paragraph == paragraph)
            .unwrap()
            .text
            .as_str()
    };
    assert_eq!(label(0), "b)");
    assert_eq!(label(1), "(4)");
    assert_eq!(label(2), "b.IV.1.");
    assert_eq!(label(15), "(5)");
    let error = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-numbering-punctuation-ancestor.docx"
        ))
        .err()
        .unwrap();
    assert!(
        error.contains("expected level 1 with label template"),
        "{error}"
    );
}
