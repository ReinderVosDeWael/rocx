use rocx::editor::{BodyBlock, ImportedDocument};
use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const BASE: &[u8] = include_bytes!("fixtures/physical-deep-decimal.docx");
const ALT: &[u8] = include_bytes!("fixtures/physical-deep-decimal-alt.docx");

fn labels(g: &PhysicalSnapshot) -> Vec<(usize, String)> {
    let mut result = Vec::new();
    for page in 0..g.rows.len() {
        for label in g.page_list_labels(page).unwrap() {
            let caret = g
                .caret_box(
                    TextPoint {
                        paragraph: label.paragraph,
                        offset: 0,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            assert_eq!(caret.page, page);
            assert!(label.x < caret.x);
            assert_eq!(g.hit_test(page, label.x, caret.top), None);
            result.push((label.paragraph, label.text.clone()));
        }
    }
    result
}

#[test]
fn nine_levels_continue_across_pages_and_restart_without_moving_body_rows() {
    let new = || LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut session = new();
    let base = session.open_sized_section_pages(BASE).unwrap();
    let warm = session.open_sized_section_pages(ALT).unwrap();
    let cold = new().open_sized_section_pages(ALT).unwrap();
    let g = warm.geometry();
    assert!(g.rows.len() > 3);
    assert_eq!(g.layout.reuse.page_hits, g.rows.len());
    assert_eq!(base.geometry().rows, g.rows);
    assert_eq!(cold.geometry().rows, g.rows);
    let before = labels(base.geometry());
    let after = labels(g);
    assert_eq!(after, labels(cold.geometry()));
    assert_eq!(
        after
            .iter()
            .map(|(p, s)| (*p, s.as_str()))
            .collect::<Vec<_>>(),
        [
            (0, "2."),
            (1, "2.1."),
            (2, "2.1.1."),
            (3, "2.1.1.1."),
            (4, "2.1.1.1.1."),
            (5, "2.1.1.1.1.1."),
            (6, "2.1.1.1.1.1.1."),
            (7, "2.1.1.1.1.1.1.1."),
            (8, "2.1.1.1.1.1.1.1.7."),
            (9, "2."),
            (10, "2.1."),
            (12, "2.1.1.1.1.1.1.1.8."),
            (13, "2.1.1.1.1.1.1.2."),
            (14, "2.1.1.1.1.1.1.2.7."),
            (15, "2.2."),
            (16, "3."),
            (17, "3.1."),
            (18, "3.1.1."),
            (19, "3.1.1.1."),
            (20, "3.1.1.1.1."),
            (21, "3.1.1.1.1.1."),
            (22, "3.1.1.1.1.1.1."),
            (23, "3.1.1.1.1.1.1.1."),
            (24, "3.1.1.1.1.1.1.1.7."),
        ]
    );
    assert_eq!(
        before
            .iter()
            .zip(&after)
            .filter(|(a, b)| a != b)
            .map(|(a, _)| a.0)
            .collect::<Vec<_>>(),
        [8, 12, 14, 24]
    );
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 8,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let changed = warm
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let edited = session.open_sized_section_pages(&changed).unwrap();
    assert_eq!(labels(edited.geometry()), after);
    let imported = ImportedDocument::open(&changed).unwrap();
    let BodyBlock::Paragraph(p) = &imported.body()[8] else {
        panic!("expected direct body paragraph");
    };
    assert_eq!(p.text, "Branc!h 9");
}

#[test]
fn a_single_reciprocal_alias_uses_its_own_counters_and_start_override() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let open =
        |session: &mut LayoutSession, bytes| session.open_sized_section_pages(bytes).unwrap();
    let direct = open(
        &mut session,
        include_bytes!("fixtures/physical-numbering-alias-direct.docx").as_slice(),
    );
    let alias = open(
        &mut session,
        include_bytes!("fixtures/physical-numbering-alias-alias.docx").as_slice(),
    );
    let overridden = open(
        &mut session,
        include_bytes!("fixtures/physical-numbering-alias-override.docx").as_slice(),
    );
    let control = open(&mut session, ALT);
    assert_eq!(direct.geometry().rows, alias.geometry().rows);
    assert_eq!(direct.geometry().rows, overridden.geometry().rows);
    assert_eq!(
        alias.geometry().layout.reuse.page_hits,
        alias.geometry().rows.len()
    );
    for page in 0..alias.geometry().rows.len() {
        assert_eq!(
            alias.geometry().page_list_labels(page),
            direct.geometry().page_list_labels(page)
        );
        assert_eq!(
            overridden.geometry().page_list_labels(page),
            control.geometry().page_list_labels(page)
        );
    }
    let expected = labels(overridden.geometry());
    let caret = overridden
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 8,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = overridden
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    assert_eq!(labels(open(&mut session, &edited).geometry()), expected);
}

#[test]
fn numbering_styles_do_not_follow_dangling_or_cyclic_aliases() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    for (bytes, diagnostic) in [
        (
            include_bytes!("fixtures/physical-numbering-alias-missing.docx").as_slice(),
            "missing numbering alias style",
        ),
        (
            include_bytes!("fixtures/physical-numbering-alias-loop.docx").as_slice(),
            "numbering style links require a reciprocal terminal definition",
        ),
    ] {
        assert_eq!(
            session.open_sized_section_pages(bytes).err().unwrap(),
            format!("body block 0: {diagnostic}")
        );
    }
}
