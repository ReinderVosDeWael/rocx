use rocx_layout::{LayoutSession, StoryKind};

#[test]
fn repeated_headers_and_footers_keep_their_own_read_only_list_numbers() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-numbered-margin-story.docx",
        ))
        .unwrap();
    let g = opened.geometry();
    let mut body = Vec::new();
    assert!(g.rows.len() > 1);
    for page in 0..g.rows.len() {
        body.extend(
            g.page_list_labels(page)
                .unwrap()
                .iter()
                .map(|label| label.text.as_str()),
        );
        let header = g.page_story(page, StoryKind::Header).unwrap();
        let footer = g.page_story(page, StoryKind::Footer).unwrap();
        for (story, labels) in [(header, &["4.", "5."][..]), (footer, &["4."][..])] {
            assert_eq!(story.list_labels.len(), labels.len());
            for (label, &text) in story.list_labels.iter().zip(labels) {
                let row = story
                    .rows
                    .iter()
                    .find(|row| row.paragraph == label.paragraph && row.line == 0)
                    .unwrap();
                assert_eq!(label.baseline, row.baseline);
                assert_eq!(row.x - label.x, 14 * 64);
                assert_eq!(label.text, text);
                assert!(g.hit_test(page, label.x, row.top).is_none());
                assert!(g.hit_test(page, row.x, row.top).is_none());
            }
        }
    }
    assert_eq!(body, ["4.", "5."]);
    assert!(
        g.page_story(g.rows.len() - 1, StoryKind::Header)
            .unwrap()
            .inherited
    );
}
