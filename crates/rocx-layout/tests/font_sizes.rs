use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const DOCX: &[u8] = include_bytes!("fixtures/physical-font-sizes.docx");

#[test]
fn sized_profile_preserves_effective_spans_and_reuses_geometry() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(
        engine.open_pages(DOCX).is_err(),
        "legacy profile stays strict"
    );
    let opened = engine.open_sized_pages(DOCX).unwrap();
    let geometry = opened.geometry();
    let spec = opened.spec();
    assert_eq!(
        (spec.width, spec.height, spec.left, spec.right),
        (4611, 5376, 640, 573)
    );
    let mut seen = [false; 2];
    for line in geometry.layout.paragraphs[0].iter() {
        for glyph in &line.glyphs {
            let large = (6..9).contains(&glyph.cluster);
            seen[usize::from(large)] = true;
            assert_eq!(glyph.font_size, if large { 1248 } else { 672 });
        }
        assert_eq!(
            line.font_size,
            line.glyphs.iter().map(|g| g.font_size).max().unwrap()
        );
    }
    assert_eq!(seen, [true, true]);
    assert!(
        geometry
            .visual_position(
                TextPoint {
                    paragraph: 0,
                    offset: 7
                },
                Affinity::Downstream,
                None
            )
            .is_none()
    );
    let mut reference = LayoutSession::new(FONT.to_vec(), 672).unwrap();
    let uniform = reference.layout_pages(&["office".into()], spec).unwrap();
    assert_eq!(geometry.layout.paragraphs[1], uniform.layout.paragraphs[0]);
    let warm = engine.open_sized_pages(DOCX).unwrap();
    assert_eq!(warm.geometry().layout.reuse.line_hits, 3);
    assert_eq!(warm.geometry().layout.reuse.page_hits, geometry.rows.len());
    assert_eq!(warm.geometry().rows, geometry.rows);
}

#[test]
fn sized_draft_reflows_and_reopens_with_the_same_layout() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(
        engine.open_sized_working_pages(DOCX, 0).is_err(),
        "drawable mixed runs are not editable"
    );
    let mut draft = engine.open_sized_working_pages(DOCX, 2).unwrap();
    let caret = draft
        .geometry()
        .visual_position(
            TextPoint {
                paragraph: 2,
                offset: 13,
            },
            Affinity::Downstream,
            None,
        )
        .unwrap();
    let edited = draft
        .apply(&mut engine, &caret, &caret, " well")
        .unwrap()
        .unwrap();
    assert_eq!(edited.point.offset, 18);
    let exported = draft.export_docx(draft.geometry()).unwrap();
    let mut cold = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap();
    let reopened = cold.open_sized_pages(&exported).unwrap();
    assert_eq!(draft.geometry().rows, reopened.geometry().rows);
    assert_eq!(
        draft.geometry().layout.paragraphs,
        reopened.geometry().layout.paragraphs
    );
    assert_eq!(draft.geometry().layout.reuse.line_hits, 2);
}
