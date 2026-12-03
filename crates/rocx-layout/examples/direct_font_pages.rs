use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, StoryKind, TextPoint};
use std::{fs, io, io::Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: direct_font_pages PRIMARY ALTERNATE INPUT \
        [--edit|--inherited-edit|--sectioned|--sectioned-edit|--sectioned-stories|\
        --sectioned-story-edit|--sectioned-spacing-edit|--sectioned-language-edit|--sectioned-diagnostic|--writer-sectioned|\
        --writer-sectioned-edit|--writer-sectioned-break-edit|--writer-sectioned-diagnostic] \
        [--primary-family FAMILY]";
    let primary = fs::read(args.next().ok_or(usage)?)?;
    let alternate = fs::read(args.next().ok_or(usage)?)?;
    let input = fs::read(args.next().ok_or(usage)?)?;
    let mode = args.next();
    let diagnostic = mode.as_ref().is_some_and(|mode| {
        mode == "--sectioned-diagnostic" || mode == "--writer-sectioned-diagnostic"
    });
    let stories = mode.as_deref() == Some(std::ffi::OsStr::new("--sectioned-stories"));
    let (sectioned, edit, primary_name) = match mode {
        None => (false, None, "Layout Primary"),
        Some(mode) if mode == "--edit" => (false, Some(2), "Layout Primary"),
        Some(mode) if mode == "--inherited-edit" => (false, Some(1), "Layout Primary"),
        Some(mode) if mode == "--sectioned" => (true, None, "Layout Primary"),
        Some(mode) if mode == "--sectioned-edit" => (true, Some(2), "Layout Primary"),
        Some(mode) if mode == "--sectioned-story-edit" => (true, Some(8), "Layout Primary"),
        Some(mode) if mode == "--sectioned-spacing-edit" => (true, Some(4), "Layout Primary"),
        Some(mode) if mode == "--sectioned-language-edit" => (true, Some(0), "Layout Primary"),
        Some(mode) if mode == "--sectioned-diagnostic" => (true, None, "Layout Primary"),
        Some(mode) if mode == "--writer-sectioned" => (true, None, "DejaVu Sans"),
        Some(mode) if mode == "--writer-sectioned-edit" => (true, Some(2), "DejaVu Sans"),
        Some(mode) if mode == "--writer-sectioned-break-edit" => (true, Some(1), "DejaVu Sans"),
        _ if diagnostic => (true, None, "DejaVu Sans"),
        _ if stories => (true, None, "Layout Primary"),
        _ => return Err(usage.into()),
    };
    let primary_name = match args.next() {
        None => primary_name.to_owned(),
        Some(flag) if flag == "--primary-family" => args
            .next()
            .filter(|_| args.next().is_none())
            .and_then(|name| name.into_string().ok())
            .ok_or(usage)?,
        _ => return Err(usage.into()),
    };
    let mut session = LayoutSession::with_direct_fonts(
        primary_name,
        primary,
        "Layout Alternate".into(),
        alternate,
        768,
    )?;
    if sectioned {
        let opened = session.open_direct_font_section_pages(&input);
        if diagnostic {
            let message = opened.err().ok_or("expected an unsupported input")?;
            serde_json::to_writer(io::stdout().lock(), &message)?;
            return Ok(());
        }
        let opened = opened?;
        if stories {
            let geometry = opened.geometry();
            let pages: Vec<_> = (0..geometry.rows.len())
                .map(|page| {
                    serde_json::json!({
                        "header": geometry.page_story(page, StoryKind::Header),
                        "footer": geometry.page_story(page, StoryKind::Footer),
                    })
                })
                .collect();
            serde_json::to_writer(io::stdout().lock(), &pages)?;
            return Ok(());
        }
        show(opened.geometry(), edit, |page, x, y| {
            opened.preview_insert(page, x, y, "!")
        })
    } else {
        let opened = session.open_direct_font_pages(&input)?;
        show(opened.geometry(), edit, |page, x, y| {
            opened.preview_insert(page, x, y, "!")
        })
    }
}

fn show(
    geometry: &PhysicalSnapshot,
    edit: Option<usize>,
    preview: impl FnOnce(usize, i32, i32) -> Result<Vec<u8>, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(paragraph) = edit {
        let caret = geometry
            .caret_box(
                TextPoint {
                    paragraph,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .ok_or("expected the fixture's selected caret")?;
        io::stdout()
            .lock()
            .write_all(&preview(caret.page, caret.x, caret.top)?)?;
    } else {
        let pages: Vec<_> = geometry
            .rows
            .iter()
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        (
                            row,
                            &geometry.layout.paragraphs[row.paragraph][row.line],
                            geometry.paragraph_font_slot(row.paragraph),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        serde_json::to_writer(io::stdout().lock(), &pages)?;
    }
    Ok(())
}
