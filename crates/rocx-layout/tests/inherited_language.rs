use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

const FACE: &[u8] = include_bytes!("fonts/EnglishWitness.ttf");
const CONTROL: &[u8] = include_bytes!("fixtures/physical-named-language-control.docx");
const DEFAULTS: &[u8] = include_bytes!("fixtures/physical-named-language-defaults.docx");
const STYLE: &[u8] = include_bytes!("fixtures/physical-named-language-style.docx");

fn catalog() -> LayoutSession {
    LayoutSession::with_direct_fonts(
        "Layout English Witness".to_owned(),
        FACE.to_vec(),
        "Layout Alternate".to_owned(),
        include_bytes!("fonts/NotoSans-subset.ttf").to_vec(),
        768,
    )
    .unwrap()
}

#[test]
fn inherited_english_localizes_body_and_story_and_changes_wrap_and_hits() {
    let mut session = catalog();
    let control = session.open_direct_font_section_pages(CONTROL).unwrap();
    let a = control.geometry();
    assert_eq!(a.layout.paragraphs[0].len(), 1);
    assert_eq!(a.layout.paragraphs[0][0].width, 3840);
    assert_eq!(a.layout.paragraphs[0][0].glyphs[0].id, 2);
    let plain_header = a.page_story(0, StoryKind::Header).unwrap();
    assert_eq!(a.layout.paragraphs[0], plain_header.layout.paragraphs[0]);

    for fixture in [DEFAULTS, STYLE] {
        // The absent-language control has identical text, faces, sizes and widths.
        let opened = session.open_direct_font_section_pages(fixture).unwrap();
        let b = opened.geometry();
        let cold = catalog().open_direct_font_section_pages(fixture).unwrap();
        assert_eq!(b.rows, cold.geometry().rows);
        assert_eq!(b.layout.paragraphs, cold.geometry().layout.paragraphs);
        let first = &b.layout.paragraphs[0];
        assert_eq!(
            first
                .iter()
                .map(|line| (line.start, line.end, line.width))
                .collect::<Vec<_>>(),
            [(0, 4, 2496), (4, 8, 2496), (8, 11, 2304)]
        );
        assert_eq!(first[0].glyphs[0].id, 3);
        assert_eq!(b.layout.paragraphs[1], a.layout.paragraphs[1]); // empty row
        assert_eq!(b.layout.paragraphs[2].len(), 2); // authored line break
        assert!(
            b.layout.paragraphs[2]
                .iter()
                .all(|line| line.glyphs[0].id == 3)
        );
        let header = b.page_story(0, StoryKind::Header).unwrap();
        assert_eq!(*first, header.layout.paragraphs[0]);
        assert_eq!(
            header.rows,
            cold.geometry()
                .page_story(0, StoryKind::Header)
                .unwrap()
                .rows
        );
        assert_eq!(b.hit_test(0, header.rows[0].x, header.rows[0].top), None);
        assert!(b.page_story(0, StoryKind::Footer).is_none());

        let point = TextPoint {
            paragraph: 0,
            offset: 1,
        };
        let caret = b.caret_box(point, Affinity::Downstream).unwrap();
        assert_eq!(
            caret.x - a.caret_box(point, Affinity::Downstream).unwrap().x,
            384
        );
        assert_eq!(b.hit_test(caret.page, caret.x, caret.top), Some((0, 1)));
        let preview = opened
            .preview_insert(caret.page, caret.x, caret.top, "A")
            .unwrap();
        let edited = session.open_direct_font_section_pages(&preview).unwrap();
        assert_eq!(edited.geometry().layout.paragraphs[0][0].glyphs[0].id, 3);

        let warm = session.open_direct_font_section_pages(fixture).unwrap();
        assert_eq!(warm.geometry().layout.paragraphs, b.layout.paragraphs);
        assert_eq!(warm.geometry().layout.reuse.shaped_hits, 3);
        let plain_again = session.open_direct_font_section_pages(CONTROL).unwrap();
        assert_eq!(
            plain_again.geometry().layout.paragraphs,
            a.layout.paragraphs
        );
        assert_eq!(plain_again.geometry().layout.reuse.shaped_hits, 3);
    }
}

#[test]
fn unsupported_language_and_script_reject_even_in_dormant_story() {
    let mut session = catalog();
    for (fixture, expected) in [
        (
            include_bytes!("fixtures/physical-named-language-dormant-language.docx").as_slice(),
            "inherited w:lang requires exactly",
        ),
        (
            include_bytes!("fixtures/physical-named-language-dormant-script.docx").as_slice(),
            "unsupported text character U+05D0: inherited w:lang requires printable ASCII",
        ),
    ] {
        let error = session
            .open_direct_font_section_pages(fixture)
            .err()
            .unwrap();
        assert!(
            error.starts_with("section 0 footer word/footer1.xml: "),
            "{error}"
        );
        assert!(error.contains(expected), "{error}");
    }
    let auto = include_bytes!("fixtures/physical-named-language-hyphenation.docx");
    let error = session.open_direct_font_section_pages(auto).err().unwrap();
    assert!(
        error.contains("unsupported active setting w:autoHyphenation"),
        "{error}"
    );
}
