use rocx_layout::{Affinity, LayoutSession, TextPoint};

const PRIMARY: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ALTERNATE: &[u8] = include_bytes!("fonts/NotoSans-subset.ttf");
const ORIGINAL: &[u8] = include_bytes!("fixtures/physical-direct-faces.docx");
const UPDATED: &[u8] = include_bytes!("fixtures/physical-direct-faces-alt.docx");
const INHERITED: &[u8] = include_bytes!("fixtures/physical-inherited-faces.docx");
const INHERITED_UPDATED: &[u8] = include_bytes!("fixtures/physical-inherited-faces-alt.docx");

fn catalog() -> LayoutSession {
    LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        PRIMARY.to_vec(),
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        768,
    )
    .unwrap()
}

#[test]
fn a_paragraph_style_only_change_reflows_inherited_text_and_empty_rows() {
    let mut session = catalog();
    let original = session.open_direct_font_pages(INHERITED).unwrap();
    let changed = session.open_direct_font_pages(INHERITED_UPDATED).unwrap();
    let cold = catalog().open_direct_font_pages(INHERITED_UPDATED).unwrap();
    let before = original.geometry();
    let after = changed.geometry();
    for (geometry, slots) in [(before, [0, 1, 1, 1]), (after, [0, 0, 1, 0])] {
        assert_eq!(
            (0..4)
                .map(|p| geometry.paragraph_font_slot(p))
                .collect::<Vec<_>>(),
            slots.map(Some)
        );
    }
    assert_eq!(before.layout.paragraphs[0], after.layout.paragraphs[0]);
    assert_ne!(before.layout.paragraphs[1], after.layout.paragraphs[1]);
    assert_eq!(before.layout.paragraphs[2], after.layout.paragraphs[2]);
    let empty_height = |rows: &rocx_layout::PhysicalSnapshot| {
        let empty = rows
            .rows
            .iter()
            .flat_map(|page| page.iter())
            .find(|row| row.paragraph == 3)
            .unwrap();
        empty.bottom - empty.top
    };
    assert_ne!(empty_height(before), empty_height(after));
    assert_eq!(after.rows, cold.geometry().rows);
    assert_eq!(after.layout.paragraphs, cold.geometry().layout.paragraphs);
    let caret = after
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edit = changed
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_direct_font_pages(&edit).unwrap();
    assert_eq!(reopened.geometry().paragraph_font_slot(1), Some(0));
}

#[test]
fn direct_faces_change_geometry_without_changing_source_positions() {
    let mut session = catalog();
    let before = session.open_direct_font_pages(ORIGINAL).unwrap();
    let warm = session.open_direct_font_pages(UPDATED).unwrap();
    let cold = catalog().open_direct_font_pages(UPDATED).unwrap();
    let before = before.geometry();
    let after = warm.geometry();
    for (snapshot, expected) in [(before, [0, 0, 1]), (after, [0, 1, 1])] {
        assert_eq!(
            (0..3)
                .map(|p| snapshot.paragraph_font_slot(p))
                .collect::<Vec<_>>(),
            expected.map(Some),
        );
        assert_eq!(snapshot.paragraph_font_slot(3), None);
    }
    let geometry = &after.layout.paragraphs;
    assert_ne!(geometry[0][0].width, geometry[1][0].width);
    assert_eq!(geometry[1], geometry[2]);
    assert_eq!(before.layout.paragraphs[0], geometry[0]);
    assert_eq!(before.layout.paragraphs[2], geometry[2]);
    assert_eq!(cold.geometry().layout.paragraphs, after.layout.paragraphs);
    assert_eq!(cold.geometry().rows, after.rows);
    assert_eq!(after.layout.reuse.line_hits, 3);
    let point = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let caret = after.caret_box(point, Affinity::Downstream).unwrap();
    assert_eq!(
        after.hit_test(caret.page, caret.x, caret.top),
        Some((point.paragraph, point.offset))
    );
    let edited = warm
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let remade = session.open_direct_font_pages(&edited).unwrap();
    assert_eq!(remade.geometry().paragraph_font_slot(2), Some(1));
}

#[test]
fn explicit_font_declarations_are_opt_in_and_unknown_faces_fail() {
    let mut legacy = LayoutSession::new(PRIMARY.to_vec(), 768).unwrap();
    assert!(legacy.open_sized_pages(ORIGINAL).is_err());
    assert!(legacy.open_direct_font_pages(ORIGINAL).is_err());
    let mut wrong_names = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        PRIMARY.to_vec(),
        "Wrong Alternate".into(),
        ALTERNATE.to_vec(),
        768,
    )
    .unwrap();
    let error = wrong_names.open_direct_font_pages(ORIGINAL).err().unwrap();
    assert!(
        error.contains("body block 2: unknown direct font"),
        "{error}"
    );
}
