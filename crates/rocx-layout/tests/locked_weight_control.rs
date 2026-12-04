use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const BOOK: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const BOLD_FACE: &[u8] = include_bytes!("fonts/DejaVuSans-Bold-subset.ttf");
const REGULAR: &[u8] = include_bytes!("fixtures/physical-locked-weight-regular.docx");
const BOLD: &[u8] = include_bytes!("fixtures/physical-locked-weight-bold.docx");
const OFF: &[u8] = include_bytes!("fixtures/physical-locked-weight-off.docx");
const NARROW: &[u8] = include_bytes!("fixtures/physical-locked-weight-narrow.docx");

fn session() -> LayoutSession {
    LayoutSession::with_weight_pair(BOOK.to_vec(), BOLD_FACE.to_vec()).unwrap()
}

#[test]
fn locked_minor_theme_requires_the_exact_family_of_the_pinned_pair() {
    let mut engine = session();
    let literal = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-english-text.docx"
        ))
        .unwrap();
    let themed = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-theme-text.docx"
        ))
        .unwrap();
    assert_eq!(literal.geometry().rows, themed.geometry().rows);
    assert_eq!(
        literal.geometry().layout.paragraphs,
        themed.geometry().layout.paragraphs
    );
    let wrong = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-theme-wrong-face.docx"
        ))
        .err()
        .unwrap();
    assert!(
        wrong.contains(
            "theme requests Cambria; locked control requires the pinned DejaVu Sans pair"
        ),
        "{wrong}"
    );
}

#[test]
fn inherited_english_participates_in_cached_shaping() {
    let mut engine = session();
    let base = include_bytes!("fixtures/physical-locked-weight-metadata-text.docx");
    let english = include_bytes!("fixtures/physical-locked-weight-english-text.docx");
    engine.open_weight_pair_section_pages(base).unwrap();
    let first = engine.open_weight_pair_section_pages(english).unwrap();
    assert_eq!(first.geometry().layout.reuse.shaped_hits, 0);
    let warm = engine.open_weight_pair_section_pages(english).unwrap();
    assert!(warm.geometry().layout.reuse.shaped_hits > 0);
    let cold = session().open_weight_pair_section_pages(english).unwrap();
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
    assert_eq!(
        warm.geometry().layout.paragraphs,
        cold.geometry().layout.paragraphs
    );
}

#[test]
fn inactive_complex_size_reuses_the_same_locked_geometry() {
    let mut engine = session();
    let plain = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-spaced-text.docx"
        ))
        .unwrap();
    let unused = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-metadata-text.docx"
        ))
        .unwrap();
    assert_eq!(plain.geometry().rows, unused.geometry().rows);
    assert_eq!(
        plain.geometry().layout.paragraphs,
        unused.geometry().layout.paragraphs
    );
    assert_eq!(
        unused.geometry().layout.reuse.page_hits,
        unused.geometry().rows.len()
    );
}

#[test]
fn authored_automatic_spacing_changes_locked_flow_without_changing_glyphs() {
    let mut engine = session();
    let plain = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-moved-text.docx"
        ))
        .unwrap();
    let spaced = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-spaced-text.docx"
        ))
        .unwrap();
    let a = plain.geometry();
    let b = spaced.geometry();
    assert_eq!(a.layout.paragraphs, b.layout.paragraphs);
    let first_height = |g: &rocx_layout::PhysicalSnapshot| g.rows[0][0].bottom - g.rows[0][0].top;
    assert_eq!(first_height(b), first_height(a));
    let point = |g: &rocx_layout::PhysicalSnapshot| {
        g.caret_box(
            TextPoint {
                paragraph: 1,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap()
    };
    let (earlier, later) = (point(a), point(b));
    assert!((later.page, later.top) > (earlier.page, earlier.top));
    let caret = b
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(b.hit_test(caret.page, caret.x, caret.top), Some((2, 2)));
}

#[test]
fn matched_move_paints_once_and_keeps_the_paragraph_read_only() {
    let mut engine = session();
    let plain = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-final-text.docx"
        ))
        .unwrap();
    let moved = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-moved-text.docx"
        ))
        .unwrap();
    assert_eq!(moved.geometry().rows, plain.geometry().rows);
    assert_eq!(
        moved.geometry().layout.paragraphs,
        plain.geometry().layout.paragraphs
    );
    let edit = |paragraph| {
        moved
            .geometry()
            .caret_box(
                TextPoint {
                    paragraph,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap()
    };
    let point = edit(1);
    assert!(
        moved
            .preview_insert(point.page, point.x, point.top, "!")
            .unwrap_err()
            .contains("revision")
    );
    let point = edit(2);
    let preview = moved
        .preview_insert(point.page, point.x, point.top, "!")
        .unwrap();
    let doc = ImportedDocument::open(&preview).unwrap();
    let BodyBlock::Paragraph(p) = &doc.body()[1] else {
        panic!("missing move paragraph")
    };
    let kinds: Vec<_> = p
        .inline_structure
        .iter()
        .filter_map(|node| {
            if let rocx::editor::ImportedInlineNode::Revision(revision) = node {
                Some(revision.kind)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(kinds, ["moveSource", "moveDestination"]);
}

#[test]
fn locked_control_composes_separate_read_only_final_text_revisions() {
    let mut engine = session();
    let direct = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-final-text.docx"
        ))
        .unwrap();
    let tracked = engine
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-tracked-text.docx"
        ))
        .unwrap();
    let geometry = tracked.geometry();
    assert_eq!(geometry.rows, direct.geometry().rows);
    assert_eq!(
        geometry.layout.paragraphs,
        direct.geometry().layout.paragraphs
    );
    assert_eq!(geometry.layout.paragraphs[1][0].end, 8);
    let at = |paragraph, offset| TextPoint { paragraph, offset };
    let inserted = geometry.caret_box(at(1, 6), Affinity::Downstream).unwrap();
    assert_eq!(
        geometry.hit_test(inserted.page, inserted.x, inserted.top),
        Some((1, 6))
    );
    assert!(
        tracked
            .preview_insert(inserted.page, inserted.x, inserted.top, "!")
            .unwrap_err()
            .contains("revision")
    );
    assert!(tracked.preview_replace(at(1, 2), at(2, 2), "!").is_err());
    let after = geometry.caret_box(at(2, 2), Affinity::Downstream).unwrap();
    let preview = tracked
        .preview_insert(after.page, after.x, after.top, "!")
        .unwrap();
    let reopened = ImportedDocument::open(&preview).unwrap();
    let BodyBlock::Paragraph(p) = &reopened.body()[1] else {
        panic!("missing tracked paragraph")
    };
    assert_eq!(
        p.inline_structure
            .iter()
            .filter(|node| matches!(node, rocx::editor::ImportedInlineNode::Revision(_)))
            .count(),
        2
    );
}

#[test]
fn terminal_locked_cache_keeps_its_bold_glyphs_and_final_caret() {
    let opened = session()
        .open_weight_pair_section_pages(include_bytes!(
            "fixtures/physical-locked-weight-terminal.docx"
        ))
        .unwrap();
    let g = opened.geometry();
    let line = &g.layout.paragraphs[0][0];
    assert_eq!(line.end, 7);
    assert_eq!(line.glyphs.last().unwrap().font_slot, 1);
    let endpoint = g
        .caret_box(
            TextPoint {
                paragraph: 0,
                offset: 7,
            },
            Affinity::Upstream,
        )
        .unwrap();
    assert!(
        opened
            .preview_insert(endpoint.page, endpoint.x, endpoint.top, "!")
            .is_err()
    );
}

#[test]
fn locked_cache_changes_width_wrap_and_ink_without_changing_source_offsets() {
    let mut layout = session();
    let plain = layout.open_weight_pair_section_pages(REGULAR).unwrap();
    let off = layout.open_weight_pair_section_pages(OFF).unwrap();
    assert_eq!(off.geometry().layout.reuse.line_hits, 2);
    assert_eq!(off.geometry().layout.reuse.page_hits, 1);
    let bold = layout.open_weight_pair_section_pages(BOLD).unwrap();
    let geom = bold.geometry();
    assert_eq!(geom.layout.reuse.line_hits, 1);
    assert_eq!(geom.layout.reuse.page_hits, 0);
    assert_eq!(plain.geometry().rows, geom.rows);
    assert_eq!(plain.geometry().layout.paragraphs[0][0].width, 4515);
    assert_eq!(geom.paragraph_font_slot(0), None);
    assert_eq!(geom.paragraph_font_slot(1), Some(0));
    let line = &geom.layout.paragraphs[0][0];
    assert_eq!((line.start, line.end, line.width), (0, 11, 4669));
    assert_eq!(
        line.glyphs
            .iter()
            .filter(|g| g.font_slot == 1)
            .map(|g| (g.id, g.cluster))
            .collect::<Vec<_>>(),
        [(34, 4), (326, 5)]
    );
    let row = &geom.rows[0][0];
    for (offset, x) in [(4, 1677), (5, 2271), (6, 2556), (7, 2840)] {
        assert_eq!(geom.hit_test(0, row.x + x, row.baseline), Some((0, offset)));
    }
    let p = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    assert_eq!(
        geom.selection_rects(p(2), p(9)),
        geom.selection_rects(p(9), p(2))
    );
    for offset in [0, 4, 6, 9] {
        let c = geom.caret_box(p(offset), Affinity::Downstream).unwrap();
        assert_eq!(
            bold.preview_insert(c.page, c.x, c.top, "!").unwrap_err(),
            "content control paragraphs are read-only in this layout profile"
        );
    }
    assert!(bold.preview_replace(p(2), p(9), "!").is_err());

    let narrow = layout.open_weight_pair_section_pages(NARROW).unwrap();
    let geometry = narrow.geometry();
    assert_eq!(geometry.rows.len(), 2);
    assert_eq!(geometry.layout.reuse.shaped_hits, 2);
    assert_eq!(geometry.layout.paragraphs[0][0].end, 8);
    assert_eq!(geometry.caret_box(p(8), Affinity::Upstream).unwrap().row, 0);
    assert_eq!(
        geometry.caret_box(p(8), Affinity::Downstream).unwrap().row,
        1
    );
    let cold = session().open_weight_pair_section_pages(NARROW).unwrap();
    assert_eq!(cold.geometry().rows, geometry.rows);
    assert_eq!(
        cold.geometry().layout.paragraphs,
        geometry.layout.paragraphs
    );
    let back = layout.open_weight_pair_section_pages(REGULAR).unwrap();
    assert_eq!(
        back.geometry().layout.paragraphs,
        plain.geometry().layout.paragraphs
    );

    let neighbor = geom
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let preview = bold
        .preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
        .unwrap();
    let source = ImportedDocument::open(BOLD).unwrap();
    let BodyBlock::Paragraph(plain) = &source.body()[1] else {
        panic!("expected ordinary neighbor");
    };
    let insert = TextInsertion {
        target: plain.anchor.clone(),
        position: 2,
        text: "!".into(),
    };
    let direct = source
        .preview_edits(EditBatch {
            text_insertions: &[insert],
            ..Default::default()
        })
        .unwrap()
        .to_docx()
        .unwrap();
    assert_eq!(preview, direct);
    let reopened = layout.open_weight_pair_section_pages(&preview).unwrap();
    assert_eq!(
        reopened.geometry().layout.paragraphs[0],
        geom.layout.paragraphs[0]
    );
}

#[test]
fn only_the_weight_pair_opener_has_this_authority() {
    let mut regular = LayoutSession::new(BOOK.to_vec(), 768).unwrap();
    assert!(
        regular
            .open_weight_pair_section_pages(BOLD)
            .err()
            .unwrap()
            .contains("pinned weight-pair")
    );
    assert!(
        regular
            .open_sized_section_pages(BOLD)
            .err()
            .unwrap()
            .contains("unformatted stored text")
    );
    assert!(LayoutSession::with_weight_pair(BOLD_FACE.to_vec(), BOOK.to_vec()).is_err());
    assert!(LayoutSession::with_weight_pair(BOOK.to_vec(), BOOK.to_vec()).is_err());
    let mut corrupt = BOLD_FACE.to_vec();
    corrupt[100] ^= 1;
    assert!(LayoutSession::with_weight_pair(BOOK.to_vec(), corrupt).is_err());
    assert!(
        session()
            .open_weight_pair_section_pages(include_bytes!(
                "fixtures/physical-inline-locked-text-control-bold.docx"
            ))
            .err()
            .unwrap()
            .contains("literal w:ascii and w:hAnsi")
    );
    assert!(
        session()
            .open_weight_pair_section_pages(include_bytes!(
                "fixtures/physical-fixed-grid-table.docx"
            ))
            .err()
            .unwrap()
            .contains("unsupported w:tbl")
    );
}
