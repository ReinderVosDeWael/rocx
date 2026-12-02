use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};

const FAMILY: &str = "Layout English Witness";
const EXACT: &[u8] = include_bytes!("fonts/EnglishWitness.ttf");
const OTHER: &[u8] = include_bytes!("fonts/NotoSans-subset.ttf");

macro_rules! fixture {
    ($variant:literal) => {
        include_bytes!(concat!("fixtures/physical-named-theme-", $variant, ".docx")).as_slice()
    };
}

fn catalog(name: &str, bytes: &[u8], alternate: bool) -> LayoutSession {
    let faces = if alternate {
        [("Layout Other", OTHER), (name, bytes)]
    } else {
        [(name, bytes), ("Layout Other", OTHER)]
    };
    LayoutSession::with_direct_fonts(
        faces[0].0.to_owned(),
        faces[0].1.to_vec(),
        faces[1].0.to_owned(),
        faces[1].1.to_vec(),
        768,
    )
    .unwrap()
}

#[test]
fn selected_theme_is_equivalent_to_the_literal_face_in_body_and_margins() {
    let mut session = catalog(FAMILY, EXACT, false);
    let literal = session
        .open_direct_font_section_pages(fixture!("literal"))
        .unwrap();
    let control = literal.geometry();
    let point = TextPoint {
        paragraph: 0,
        offset: 2,
    };
    let caret = control.caret_box(point, Affinity::Downstream).unwrap();
    let header = control.page_story(0, StoryKind::Header).unwrap();
    assert_eq!(control.layout.paragraphs[0].len(), 3);
    assert_eq!(control.layout.paragraphs[0][0].glyphs[0].id, 3);
    for input in [fixture!("defaults"), fixture!("style")] {
        let opened = session.open_direct_font_section_pages(input).unwrap();
        let warmed = opened.geometry();
        let cold = catalog(FAMILY, EXACT, false)
            .open_direct_font_section_pages(input)
            .unwrap();
        assert_eq!(warmed.rows, control.rows);
        assert_eq!(warmed.rows, cold.geometry().rows);
        assert_eq!(warmed.layout.paragraphs, control.layout.paragraphs);
        assert_eq!(warmed.layout.reuse.shaped_hits, 3);
        assert_eq!(warmed.layout.reuse.line_hits, 3);
        assert_eq!(
            warmed.caret_box(point, Affinity::Downstream).unwrap().x,
            caret.x
        );
        assert_eq!(
            warmed.hit_test(caret.page, caret.x, caret.top),
            Some((0, 2))
        );
        let story = warmed.page_story(0, StoryKind::Header).unwrap();
        assert_eq!(story.rows, header.rows);
        assert_eq!(story.layout.paragraphs, header.layout.paragraphs);
        assert_eq!(warmed.hit_test(0, story.rows[0].x, story.rows[0].top), None);
        assert!(warmed.page_story(0, StoryKind::Footer).is_none());

        let edited = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let a = session.open_direct_font_section_pages(&edited).unwrap();
        let b = catalog(FAMILY, EXACT, false)
            .open_direct_font_section_pages(&edited)
            .unwrap();
        assert_eq!(
            a.geometry().layout.paragraphs,
            b.geometry().layout.paragraphs
        );
        assert_eq!(a.geometry().rows, b.geometry().rows);
    }
}

#[test]
fn an_exact_alternate_can_shape_the_body_but_not_a_primary_only_story() {
    let mut session = catalog(FAMILY, EXACT, true);
    let opened = session
        .open_direct_font_section_pages(fixture!("alternate"))
        .unwrap();
    let geometry = opened.geometry();
    assert!((0..3).all(|p| geometry.paragraph_font_slot(p) == Some(1)));
    assert_eq!(geometry.layout.paragraphs[0][0].glyphs[0].id, 3);
    assert_eq!(
        geometry.rows,
        catalog(FAMILY, EXACT, false)
            .open_direct_font_section_pages(fixture!("alternate"))
            .unwrap()
            .geometry()
            .rows
    );
    assert!(
        session
            .open_direct_font_section_pages(fixture!("defaults"))
            .err()
            .unwrap()
            .contains(
                "story requires primary font \"Layout Other\", found \"Layout English Witness\""
            )
    );
    let warmed = session
        .open_direct_font_section_pages(fixture!("alternate"))
        .unwrap();
    assert_eq!(warmed.geometry().layout.reuse.shaped_hits, 3);
}

#[test]
fn missing_unsupported_and_forged_theme_inputs_do_not_publish_geometry() {
    let mut session = catalog(FAMILY, EXACT, false);
    for (input, expected) in [
        (fixture!("missing"), "missing main-part theme relationship"),
        (
            fixture!("unsupported"),
            "requires a literal nonempty typeface",
        ),
        (
            fixture!("dormant-script"),
            "section 0 footer word/footer1.xml: word/footer1.xml block 0: unsupported text character U+05D0: inherited theme font requires printable ASCII",
        ),
    ] {
        let error = session.open_direct_font_section_pages(input).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }
    assert!(
        session
            .open_direct_font_pages(fixture!("defaults"))
            .is_err()
    );
    assert!(
        session
            .open_sized_section_pages(fixture!("defaults"))
            .err()
            .unwrap()
            .contains("unsupported inherited run property w:rFonts")
    );
    for (name, font, expected) in [
        ("layout english witness", EXACT, "unknown theme font"),
        (
            FAMILY,
            OTHER,
            "supplied font bytes do not verify theme family",
        ),
    ] {
        assert!(
            catalog(name, font, false)
                .open_direct_font_section_pages(fixture!("defaults"))
                .err()
                .unwrap()
                .contains(expected)
        );
    }
}

#[test]
fn solely_dormant_themed_content_still_verifies_the_primary_font_bytes() {
    let input = fixture!("dormant-only");
    let configured = catalog(FAMILY, EXACT, false)
        .open_direct_font_section_pages(input)
        .unwrap();
    assert!(
        configured
            .geometry()
            .page_story(0, StoryKind::Footer)
            .is_none()
    );
    let error = catalog(FAMILY, OTHER, false)
        .open_direct_font_section_pages(input)
        .err()
        .unwrap();
    assert_eq!(
        error,
        "section 0 footer word/footer1.xml: story block 0: supplied font bytes do not verify theme family \"Layout English Witness\""
    );
}

#[test]
fn symbol_cmap_cannot_stand_in_for_latin_even_with_exact_family_metadata() {
    let mut symbol = EXACT.to_vec();
    // Retag one of the synthetic face's cmap encodings as Windows Symbol.
    // Its ordinary Unicode mapping and all family records remain present.
    let count = u16::from_be_bytes(symbol[4..6].try_into().unwrap());
    let (entries, _) = symbol[12..12 + usize::from(count) * 16].as_chunks::<16>();
    let entry = entries.iter().find(|entry| &entry[..4] == b"cmap").unwrap();
    let cmap = u32::from_be_bytes(entry[8..12].try_into().unwrap()) as usize;
    symbol[cmap + 4..cmap + 8].copy_from_slice(&[0, 3, 0, 0]);
    let error = catalog(FAMILY, &symbol, false)
        .open_direct_font_section_pages(fixture!("defaults"))
        .err()
        .unwrap();
    assert!(
        error.contains("supplied font bytes do not verify theme family"),
        "{error}"
    );
}
