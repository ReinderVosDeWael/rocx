use std::sync::Arc;

use rocx::editor::{BodyBlock, ImportedDocument, LayoutEdit, LayoutField, LayoutValue};
use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

const INPUT: &[u8] = include_bytes!("fixtures/physical-default-page-stories.docx");
const ALIGNED: &[u8] = include_bytes!("fixtures/physical-aligned-page-stories.docx");
const JUSTIFIED: &[u8] = include_bytes!("fixtures/physical-justified-page-stories.docx");
const VARIANTS: &[u8] = include_bytes!("fixtures/physical-variant-page-stories.docx");
const COLORED: &[u8] = include_bytes!("fixtures/physical-colored-page-stories.docx");
const CLUSTER_CUT: &[u8] = include_bytes!("fixtures/physical-story-color-cluster-cut.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const METADATA: &[u8] = include_bytes!("fixtures/physical-metadata-page-stories.docx");
const DIRTY_METADATA: &[u8] = include_bytes!("fixtures/physical-metadata-page-stories-dirty.docx");
const LOCKED_PAGE: &[u8] = include_bytes!("fixtures/physical-page-cache-stories-locked.docx");
const UNLOCKED_PAGE: &[u8] = include_bytes!("fixtures/physical-page-cache-stories-unlocked.docx");
const PLAIN_PAGE: &[u8] = include_bytes!("fixtures/physical-page-cache-stories-plain.docx");

#[test]
fn locked_margin_page_caches_match_literal_text_on_each_inherited_sheet() {
    let mut layout = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = layout.open_sized_section_pages(PLAIN_PAGE).unwrap();
    let locked = layout.open_sized_section_pages(LOCKED_PAGE).unwrap();
    let g = locked.geometry();
    assert_eq!(g.rows, plain.geometry().rows);
    assert_eq!(g.rows.len(), 3);
    for page in 0..g.rows.len() {
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let cached = g.page_story(page, kind).unwrap();
            let expected = plain.geometry().page_story(page, kind).unwrap();
            assert_eq!(cached.layout.paragraphs, expected.layout.paragraphs);
            assert_eq!(cached.rows, expected.rows);
            assert_eq!(cached.inherited, page == 2);
            assert_eq!(g.hit_test(page, cached.rows[0].x, cached.rows[0].top), None);
        }
    }
    let error = layout
        .open_sized_section_pages(UNLOCKED_PAGE)
        .err()
        .unwrap();
    assert!(error.contains("section 0 header word/header1.xml"));
    assert!(error.contains("PAGE and NUMPAGES require an explicitly locked cache"));
}

#[test]
fn margin_metadata_paints_saved_results_without_creating_body_positions() {
    let mut layout = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = layout.open_sized_section_pages(INPUT).unwrap();
    let fields = layout.open_sized_section_pages(METADATA).unwrap();
    let g = fields.geometry();
    assert_eq!(g.rows, plain.geometry().rows);
    assert_eq!(g.layout.reuse.page_hits, 3);
    for page in 0..g.rows.len() {
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let story = g.page_story(page, kind).unwrap();
            let expected = plain.geometry().page_story(page, kind).unwrap();
            assert_eq!(story.layout.paragraphs, expected.layout.paragraphs);
            assert_eq!(story.rows, expected.rows);
            assert_eq!(story.inherited, page == 2);
            assert_eq!(g.hit_test(page, story.rows[0].x, story.rows[0].top), None);
        }
    }
    let error = layout
        .open_sized_section_pages(DIRTY_METADATA)
        .err()
        .unwrap();
    assert!(error.contains("section 0 header word/header1.xml"));
    assert!(error.contains("requires a clean stored result"));
}

#[test]
fn title_precedes_even_and_selection_tracks_physical_parity_after_repagination() {
    use rocx::HeaderFooterType::{Default, Even, First};
    let source = ImportedDocument::open(COLORED).unwrap();
    let stories = source.stories().unwrap();
    let physical_part = |variant| {
        stories
            .iter()
            .find(|s| s.kind == StoryKind::Header && s.section_index == 0 && s.variant == variant)
            .unwrap()
            .part_name
            .as_str()
    };
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let opened = engine.open_sized_section_pages(COLORED).unwrap();
    let original = opened.geometry();
    assert_eq!(original.rows.len(), 4);
    for (page, variant) in [First, Even, Default, First].into_iter().enumerate() {
        let header = original.page_story(page, StoryKind::Header).unwrap();
        assert_eq!(header.part_name.as_ref(), physical_part(variant));
        assert_eq!(header.inherited, page == 3);
        assert_eq!(
            original.page_story(page, StoryKind::Footer).is_some(),
            page == 2
        );
    }
    let sections = source.sections().unwrap();
    let title_off = || {
        LayoutEdit::Section(
            sections[1].anchor.clone(),
            LayoutField::TitlePage,
            Some(LayoutValue::Boolean(false)),
        )
    };
    let no_title = source
        .preview_layout(&[title_off()])
        .unwrap()
        .to_docx()
        .unwrap();
    let no_title = engine.open_sized_section_pages(&no_title).unwrap();
    let before_move = no_title.geometry();
    assert_eq!(before_move.layout.reuse.page_hits, 4);
    assert_eq!(
        before_move
            .page_story(3, StoryKind::Header)
            .unwrap()
            .part_name
            .as_ref(),
        physical_part(Even)
    );
    let moved = source
        .preview_layout(&[
            title_off(),
            LayoutEdit::Section(
                sections[0].anchor.clone(),
                LayoutField::PageHeight,
                Some(LayoutValue::Integer(3080)),
            ),
        ])
        .unwrap()
        .to_docx()
        .unwrap();
    let moved = engine.open_sized_section_pages(&moved).unwrap();
    let after_move = moved.geometry();
    assert_eq!(after_move.rows.len(), 3);
    assert!(Arc::ptr_eq(&before_move.rows[3], &after_move.rows[2]));
    let header = after_move.page_story(2, StoryKind::Header).unwrap();
    assert_eq!(header.part_name.as_ref(), physical_part(Default));
    assert!(header.inherited);
    assert_eq!(header.rows.len(), 1);
    assert_eq!(
        header
            .glyph_colors
            .iter()
            .map(|span| (span.row, span.rgb))
            .collect::<Vec<_>>(),
        [(0, [192, 32, 48]), (0, [32, 80, 176])]
    );
    let footer = after_move.page_story(2, StoryKind::Footer).unwrap();
    assert!(footer.inherited);
    assert_eq!(footer.glyph_colors[0].rgb, [99, 48, 153]);
}

#[test]
fn inherited_story_uses_each_sections_width_without_changing_body_hits() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(engine.open_sized_pages(INPUT).is_err());
    let opened = engine.open_sized_section_pages(INPUT).unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.rows.len(), 3);
    assert_eq!(
        geometry
            .rows
            .iter()
            .map(|rows| rows.len())
            .collect::<Vec<_>>(),
        [4, 3, 2],
    );
    let first = geometry.page_story(0, StoryKind::Header).unwrap();
    let second = geometry.page_story(1, StoryKind::Header).unwrap();
    let inherited = geometry.page_story(2, StoryKind::Header).unwrap();
    assert!(std::ptr::eq(first, second));
    assert_eq!(first.part_name.as_ref(), "word/header1.xml");
    assert_eq!(inherited.part_name, first.part_name);
    assert!(!first.inherited && inherited.inherited);
    assert_eq!((first.rows.len(), inherited.rows.len()), (2, 1));
    assert_eq!((first.rows[0].x, first.rows[0].top), (640, 512));
    assert_eq!((inherited.rows[0].x, inherited.rows[0].top), (768, 640));
    for page in 0..3 {
        let footer = geometry.page_story(page, StoryKind::Footer).unwrap();
        let header = geometry.page_story(page, StoryKind::Header).unwrap();
        let body = &geometry.rows[page];
        let spec = geometry.page_metrics(page).unwrap().spec;
        let footer_y = if page == 2 { 640 } else { 512 };
        assert_eq!(footer.part_name.as_ref(), "word/footer1.xml");
        assert_eq!(footer.inherited, page == 2);
        assert!(header.rows.last().unwrap().bottom <= body[0].top);
        assert!(footer.rows[0].top >= body.last().unwrap().bottom);
        assert_eq!(footer.rows[0].bottom, spec.height - footer_y);
        assert_eq!(
            geometry.hit_test(page, header.rows[0].x, header.rows[0].top),
            None
        );
        assert_eq!(
            geometry.hit_test(page, footer.rows[0].x, footer.rows[0].top),
            None
        );
    }
    assert!(geometry.page_story(3, StoryKind::Footer).is_none());
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 7,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let updated = engine.open_sized_section_pages(&edited).unwrap();
    let after = updated.geometry().page_story(2, StoryKind::Header).unwrap();
    assert_eq!(after.rows, inherited.rows);
    assert_eq!(after.layout.paragraphs, inherited.layout.paragraphs);
    let edited = ImportedDocument::open(&edited).unwrap();
    let BodyBlock::Paragraph(target) = &edited.body()[7] else {
        unreachable!()
    };
    assert_eq!(target.text, "!Row 8");
}

#[test]
fn direct_alignment_places_each_story_line_at_the_effective_section_width() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = engine.open_sized_section_pages(INPUT).unwrap();
    let aligned = engine.open_sized_section_pages(ALIGNED).unwrap();
    let geometry = aligned.geometry();
    assert_eq!(geometry.rows, plain.geometry().rows);
    assert_eq!(geometry.layout.reuse.page_hits, 3);

    for (page, header_lines) in [2, 2, 1].into_iter().enumerate() {
        let spec = geometry.page_metrics(page).unwrap().spec;
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let story = geometry.page_story(page, kind).unwrap();
            let plain = plain.geometry().page_story(page, kind).unwrap();
            assert_eq!(story.part_name, plain.part_name);
            assert_eq!(story.inherited, page == 2);
            assert_eq!(story.layout.paragraphs, plain.layout.paragraphs);
            assert_eq!(
                story.rows.len(),
                if kind == StoryKind::Header {
                    header_lines
                } else {
                    1
                }
            );
            for (row, unaligned) in story.rows.iter().zip(plain.rows.iter()) {
                let line = &story.layout.paragraphs[row.paragraph][row.line];
                let spare = spec.width - spec.left - spec.right - line.width;
                let offset = if kind == StoryKind::Header {
                    spare / 2
                } else {
                    spare
                };
                assert!(offset > 0);
                assert_eq!(row.x, spec.left + offset);
                assert_eq!(
                    (row.top, row.baseline, row.bottom),
                    (unaligned.top, unaligned.baseline, unaligned.bottom)
                );
                let point = (page, row.x, row.top);
                assert!(geometry.hit_test(point.0, point.1, point.2).is_none());
                assert!(
                    aligned
                        .preview_insert(point.0, point.1, point.2, "!")
                        .is_err()
                );
            }
        }
    }

    let error = engine.open_sized_section_pages(JUSTIFIED).err().unwrap();
    assert!(
        error.contains("section 0 footer word/footer1.xml"),
        "{error}"
    );
    assert!(error.contains("word/footer1.xml block 0"), "{error}");
    assert!(
        error.contains("expected explicit left, center, or right story alignment"),
        "{error}"
    );
    let warm = engine.open_sized_section_pages(ALIGNED).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
}

#[test]
fn invalid_story_band_keeps_last_successful_body_checkpoint() {
    let source = ImportedDocument::open(INPUT).unwrap();
    let sections = source.sections().unwrap();
    let too_small = source
        .preview_layout(&[LayoutEdit::Section(
            sections[0].anchor.clone(),
            LayoutField::MarginHeader,
            Some(LayoutValue::Integer(442)),
        )])
        .unwrap()
        .to_docx()
        .unwrap();
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let before = engine.open_sized_section_pages(INPUT).unwrap();
    let message = engine.open_sized_section_pages(&too_small).err().unwrap();
    assert!(
        message.contains("section 0 header word/header1.xml"),
        "{message}"
    );
    let warm = engine.open_sized_section_pages(INPUT).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
    for (before, after) in before.geometry().rows.iter().zip(&warm.geometry().rows) {
        assert!(Arc::ptr_eq(before, after));
    }
}

#[test]
fn direct_rgb_uses_only_selected_story_glyphs_without_changing_body_source() {
    let mut engine = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let plain = engine.open_sized_section_pages(VARIANTS).unwrap();
    let colored = engine.open_sized_section_pages(COLORED).unwrap();
    let geometry = colored.geometry();
    assert_eq!(geometry.layout.reuse.page_hits, 4);
    assert_eq!(
        geometry.layout.paragraphs,
        plain.geometry().layout.paragraphs
    );
    assert_eq!(geometry.rows, plain.geometry().rows);
    let red = [192, 32, 48];
    let blue = [32, 80, 176];
    let purple = [99, 48, 153];
    for page in 0..4 {
        assert!(geometry.page_glyph_colors(page).unwrap().is_empty());
        for kind in [StoryKind::Header, StoryKind::Footer] {
            let Some(original) = plain.geometry().page_story(page, kind) else {
                assert!(geometry.page_story(page, kind).is_none());
                continue;
            };
            let story = geometry.page_story(page, kind).unwrap();
            assert_eq!(story.part_name, original.part_name);
            assert_eq!(story.inherited, page == 3);
            assert_eq!(story.rows, original.rows);
            assert_eq!(story.layout.paragraphs, original.layout.paragraphs);
            for (row_index, row) in story.rows.iter().enumerate() {
                assert!(geometry.hit_test(page, row.x, row.top).is_none());
                assert!(colored.preview_insert(page, row.x, row.top, "!").is_err());
                let line = &story.layout.paragraphs[row.paragraph][row.line];
                for (glyph, placed) in line.glyphs.iter().enumerate() {
                    let color = story.glyph_colors.iter().find_map(|span| {
                        (span.row == row_index && (span.start..span.end).contains(&glyph))
                            .then_some(span.rgb)
                    });
                    let expected = match (kind, page, placed.cluster) {
                        (StoryKind::Footer, _, 0..3) => None,
                        (StoryKind::Footer, _, _) => Some(purple),
                        (StoryKind::Header, 1, _) | (StoryKind::Header, 2, 6..) => Some(blue),
                        _ => Some(red),
                    };
                    assert_eq!(color, expected, "{kind:?} page {page} glyph {placed:?}");
                }
            }
        }
    }
    assert_eq!(
        geometry
            .page_story(2, StoryKind::Header)
            .unwrap()
            .rows
            .len(),
        2
    );
    let cut = engine.open_sized_section_pages(CLUSTER_CUT).err().unwrap();
    assert!(cut.contains("section 0 header word/header2.xml"), "{cut}");
    assert!(
        cut.contains("story block 0: direct color at scalar 2 cuts a shaped cluster"),
        "{cut}"
    );
    let warm = engine.open_sized_section_pages(COLORED).unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 4);

    let at = TextPoint {
        paragraph: 7,
        offset: 0,
    };
    let caret = geometry.caret_box(at, Affinity::Downstream).unwrap();
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((7, 0))
    );
    let edited = colored
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let edited = engine.open_sized_section_pages(&edited).unwrap();
    let inherited = edited.geometry().page_story(3, StoryKind::Header).unwrap();
    assert!(inherited.inherited);
    assert_eq!(
        inherited.glyph_colors,
        geometry
            .page_story(3, StoryKind::Header)
            .unwrap()
            .glyph_colors
    );
}
