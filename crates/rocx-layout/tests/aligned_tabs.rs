use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutTab, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const CENTER: &[u8] = include_bytes!("fixtures/physical-aligned-tabs.docx");
const RIGHT: &[u8] = include_bytes!("fixtures/physical-aligned-tabs-alt.docx");
const OVERLAP: &[u8] = include_bytes!("fixtures/physical-aligned-tabs-overlap.docx");

#[test]
fn aligned_fields_keep_source_hits_and_mode_only_changes_reuse_only_shapes() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    for (is_center, bytes) in [(true, CENTER), (false, RIGHT)] {
        let source = session.open_sized_section_pages(bytes).unwrap();
        let geometry = source.geometry();
        let cold = LayoutSession::new(FONT.to_vec(), 768)
            .unwrap()
            .open_sized_section_pages(bytes)
            .unwrap();
        assert_eq!(geometry.rows, cold.geometry().rows);
        assert_eq!(
            geometry.layout.paragraphs,
            cold.geometry().layout.paragraphs
        );
        if !is_center {
            let reuse = &geometry.layout.reuse;
            assert_eq!(
                (reuse.shaped_hits, reuse.line_hits, reuse.page_hits),
                (2, 1, 0)
            );
        }
        let caret = |offset| {
            geometry
                .caret_box(point(offset), Affinity::Downstream)
                .unwrap()
        };
        for (row, start) in [1, 8].into_iter().enumerate() {
            let line = &geometry.layout.paragraphs[0][row];
            assert_eq!(line.glyphs.len(), 4);
            for tab in [start, start + 2] {
                assert!(!line.glyphs.iter().any(|glyph| glyph.cluster == tab));
                let rect = geometry
                    .selection_rects(point(tab), point(tab + 1))
                    .unwrap()[0];
                assert_eq!((rect.left, rect.right), (caret(tab).x, caret(tab + 1).x));
                assert!(rect.right - rect.left > 2);
                assert_eq!(
                    geometry.hit_test(0, rect.left + 1, rect.top),
                    Some((0, tab))
                );
                assert_eq!(
                    geometry.hit_test(0, rect.right - 1, rect.top),
                    Some((0, tab + 1))
                );
            }
            let first_field = (caret(start + 1).x, caret(start + 2).x);
            if is_center {
                assert!((first_field.0 + first_field.1 - 2 * (640 + 1152)).abs() <= 1);
            } else {
                assert_eq!(first_field.1, 640 + 1152);
            }
            assert_eq!(caret(start + 5).x, 640 + 2880);
        }
        // A tabbed paragraph remains selectable but is not a plain preview target.
        let tab = caret(2);
        let error = source
            .preview_insert(tab.page, tab.x, tab.top, "!")
            .unwrap_err();
        assert!(error.contains("range requires a plain direct body paragraph"));
    }
    let reopened = session.open_sized_section_pages(CENTER).unwrap();
    assert_eq!(reopened.geometry().layout.reuse.line_hits, 2);
}

#[test]
fn unsupported_tabs_and_overlapping_fields_reject_without_losing_cached_pages() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    session.open_sized_section_pages(CENTER).unwrap();
    let reject = |session: &mut LayoutSession, bytes: &[u8], message: &str| {
        let error = session.open_sized_section_pages(bytes).err().unwrap();
        assert!(error.contains(message), "{error}");
    };
    reject(
        &mut session,
        OVERLAP,
        "no positive selectable advance at scalar 1",
    );

    let input = ImportedDocument::open(CENTER).unwrap();
    let BodyBlock::Paragraph(paragraph) = &input.body()[0] else {
        unreachable!()
    };
    for (alignment, leader) in [
        ("decimal", None),
        ("clear", None),
        ("bar", None),
        ("right", Some("dot")),
    ] {
        let edited = input
            .preview_layout(&[LayoutEdit::Paragraph(
                paragraph.anchor.clone(),
                LayoutField::TabStops,
                Some(LayoutValue::Tabs(vec![LayoutTab {
                    position: 360,
                    alignment: alignment.into(),
                    leader: leader.map(str::to_owned),
                }])),
            )])
            .unwrap()
            .to_docx()
            .unwrap();
        reject(&mut session, &edited, "without leaders");
    }
    assert!(session.open_sized_pages(RIGHT).is_err());
    let reopened = session.open_sized_section_pages(CENTER).unwrap();
    assert_eq!(reopened.geometry().layout.reuse.line_hits, 2);
    assert_eq!(reopened.geometry().layout.reuse.page_hits, 1);
}
