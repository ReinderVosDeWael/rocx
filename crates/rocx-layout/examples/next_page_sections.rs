//! Describe a NextPage fixture or export the later-section test insertion.
use std::io::{self, Write};

use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, StoryKind, TextPoint};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = concat!(
        "usage: next_page_sections FONT INPUT [--diagnostic|--bookmarks|--bookmark-links|--comment-ranges",
        "|--edit|--column-edit|--story-edit|--list-edit|--oblique-list|--oblique-list-edit|--border-edit|--table-edit|--image-edit",
        "|--spacing-edit|--auto-spacing|--auto-spacing-edit|--inherited-spacing-edit|--variant-link-reflow",
        "|--footnote-edit|--color-edit|--link-edit|--bookmark-edit",
        "|--bookmark-link-edit|--cross-bookmark-edit|--comment-range-edit|--cross-comment-edit|--underline-edit|--tab-edit|--default-tab-edit|--field-edit|--revision-edit",
        "|--control-edit|--inline-break-edit|--justify-edit|--locked-ref-edit|--fraction-edit|--chart-edit|--keep-oversized]"
    );
    let font = std::fs::read(args.next().ok_or(usage)?)?;
    let input = std::fs::read(args.next().ok_or(usage)?)?;
    let reflow = " Alpha".repeat(24);
    let mut insert = "!";
    let mode = args.next();
    let oblique = mode
        .as_ref()
        .is_some_and(|mode| mode == "--oblique-list" || mode == "--oblique-list-edit");
    let single_section = mode
        .as_ref()
        .is_some_and(|mode| mode == "--auto-spacing" || mode == "--auto-spacing-edit");
    let edit = match mode {
        None => None,
        Some(mode) if mode == "--oblique-list" && args.next().is_none() => None,
        Some(mode) if mode == "--comment-ranges" && args.next().is_none() => {
            let opened = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            println!(
                "{}",
                serde_json::to_string(opened.geometry().comment_ranges())?
            );
            return Ok(());
        }
        Some(mode) if mode == "--comment-range-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 1,
            offset: 2,
        }),
        Some(mode) if mode == "--cross-comment-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 5,
            offset: 2,
        }),
        Some(mode) if mode == "--auto-spacing" && args.next().is_none() => None,
        Some(mode) if mode == "--diagnostic" && args.next().is_none() => {
            let error = LayoutSession::new(font, 768)?
                .open_sized_section_pages(&input)
                .err()
                .ok_or("expected the input to be rejected")?;
            println!("{}", serde_json::to_string(&error)?);
            return Ok(());
        }
        Some(mode) if mode == "--bookmarks" && args.next().is_none() => {
            let opened = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            println!("{}", serde_json::to_string(opened.geometry().bookmarks())?);
            return Ok(());
        }
        Some(mode) if mode == "--bookmark-links" && args.next().is_none() => {
            let opened = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            println!(
                "{}",
                serde_json::to_string(opened.geometry().bookmark_links())?
            );
            return Ok(());
        }
        Some(mode) if mode == "--edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 3,
            offset: 3,
        }),
        Some(mode) if mode == "--cross-bookmark-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 3,
            offset: 2,
        }),
        Some(mode) if mode == "--column-edit" && args.next().is_none() => {
            insert = " A A";
            Some(TextPoint {
                paragraph: 0,
                offset: 1,
            })
        }
        Some(mode) if mode == "--floating-repage" && args.next().is_none() => {
            insert = &reflow;
            Some(TextPoint {
                paragraph: 0,
                offset: 1,
            })
        }
        Some(mode) if mode == "--catalog-bullet-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 1,
            offset: 5,
        }),
        Some(mode) if mode == "--catalog-replacement-edit" && args.next().is_none() => {
            Some(TextPoint {
                paragraph: 0,
                offset: 5,
            })
        }
        Some(mode) if mode == "--story-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 7,
            offset: 0,
        }),
        Some(mode) if mode == "--variant-link-reflow" && args.next().is_none() => {
            insert = &reflow;
            Some(TextPoint {
                paragraph: 5,
                offset: 5,
            })
        }
        Some(mode)
            if (mode == "--list-edit" || mode == "--oblique-list-edit")
                && args.next().is_none() =>
        {
            Some(TextPoint {
                paragraph: 3,
                offset: 5,
            })
        }
        Some(mode) if mode == "--border-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 4,
            offset: 2,
        }),
        Some(mode) if mode == "--inherited-spacing-edit" && args.next().is_none() => {
            Some(TextPoint {
                paragraph: 4,
                offset: 6,
            })
        }
        Some(mode)
            if (mode == "--table-edit"
                || mode == "--image-edit"
                || mode == "--locked-ref-edit"
                || mode == "--fraction-edit"
                || mode == "--chart-edit"
                || mode == "--default-tab-edit"
                || mode == "--spacing-edit"
                || mode == "--bookmark-link-edit"
                || mode == "--auto-spacing-edit"
                || mode == "--footnote-edit")
                && args.next().is_none() =>
        {
            Some(TextPoint {
                paragraph: 2,
                offset: 2,
            })
        }
        Some(mode)
            if (mode == "--color-edit"
                || mode == "--link-edit"
                || mode == "--bookmark-edit"
                || mode == "--underline-edit"
                || mode == "--tab-edit"
                || mode == "--field-edit"
                || mode == "--revision-edit"
                || mode == "--control-edit"
                || mode == "--justify-edit"
                || mode == "--inline-break-edit")
                && args.next().is_none() =>
        {
            Some(TextPoint {
                paragraph: 1,
                offset: 2,
            })
        }
        Some(mode) if mode == "--keep-oversized" && args.next().is_none() => {
            let source = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            io::stdout().lock().write_all(&source.preview_replace(
                TextPoint {
                    paragraph: 3,
                    offset: 0,
                },
                TextPoint {
                    paragraph: 3,
                    offset: 4,
                },
                "Alpha Delta Alpha Delta",
            )?)?;
            return Ok(());
        }
        _ => return Err(usage.into()),
    };
    let mut session = if oblique {
        LayoutSession::with_numbering_oblique(
            font,
            include_bytes!("../tests/fonts/DejaVuSans-Oblique-subset.ttf").to_vec(),
        )?
    } else {
        LayoutSession::new(font, 768)?
    };
    if single_section {
        let source = session.open_sized_pages(&input)?;
        return write_output(source.geometry(), edit, |page, x, y| {
            source.preview_insert(page, x, y, insert)
        });
    }
    let source = session.open_sized_section_pages(&input)?;
    write_output(source.geometry(), edit, |page, x, y| {
        source.preview_insert(page, x, y, insert)
    })
}

fn write_output(
    geometry: &PhysicalSnapshot,
    edit: Option<TextPoint>,
    preview: impl FnOnce(usize, i32, i32) -> Result<Vec<u8>, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(point) = edit {
        let caret = geometry
            .caret_box(point, Affinity::Downstream)
            .ok_or("expected the fixture's edit caret")?;
        io::stdout()
            .lock()
            .write_all(&preview(caret.page, caret.x, caret.top)?)?;
    } else {
        let pages: Vec<_> = geometry
            .rows
            .iter()
            .enumerate()
            .map(|(page, rows)| {
                let rows: Vec<_> = rows
                    .iter()
                    .map(|row| (row, &geometry.layout.paragraphs[row.paragraph][row.line]))
                    .collect();
                json!({
                    "metrics": geometry.page_metrics(page), "rows": rows,
                    "header": geometry.page_story(page, StoryKind::Header),
                    "footer": geometry.page_story(page, StoryKind::Footer),
                    "labels": geometry.page_list_labels(page),
                    "tables": geometry.page_table_rows(page),
                    "colors": geometry.page_glyph_colors(page),
                    "parityBlank": geometry.is_parity_blank(page),
                    "links": geometry.page_links(page),
                    "images": geometry.page_images(page),
                    "ellipses": geometry.page_ellipses(page),
                    "fractions": geometry.page_fractions(page),
                    "charts": geometry.page_charts(page),
                    "labeledShapes": geometry.page_labeled_shapes(page),
                    "textBoxes": geometry.page_text_boxes(page),
                    "underlines": geometry.page_underlines(page),
                    "footnote": geometry.page_footnote(page),
                    "footnotes": geometry.page_footnotes(page),
                    "borders": geometry.page_borders(page),
                    "columnSeparator": geometry.page_column_separator(page),
                    "pageNumberLabel": geometry.page_number_label(page),
                    "lineNumbers": geometry.page_line_numbers(page),
                })
            })
            .collect();
        println!("{}", serde_json::to_string(&pages)?);
    }
    Ok(())
}
