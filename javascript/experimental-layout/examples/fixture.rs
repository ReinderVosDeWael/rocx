#![recursion_limit = "256"]

use rocx::editor::ImportedDocument;
use rocx_layout::{
    Affinity, CaretMove, LayoutSession, PageSpec, PhysicalSnapshot, SectionedPages, StoryKind,
    TextPoint, VisualPosition,
};
use serde_json::{Value, json};

#[path = "../../../crates/rocx-layout/examples/format_revision/oracle.rs"]
mod format_revision;
#[path = "../../../crates/rocx-layout/examples/locked_weight_control/oracle.rs"]
mod locked_weight_control;
#[path = "../../../crates/rocx-layout/examples/weighted_table/oracle.rs"]
mod weighted_table;

fn main() {
    let font_path = std::env::args_os().nth(1).expect("expected font path");
    let font = std::fs::read(font_path).expect("read font");
    let (font_size, width, lines_per_page) = (768, 2200, 2);
    let paragraphs = ["A😀e\u{301} office", "\nA\n", "fixed tail"].map(String::from);
    let edit = ["AB😀e\u{301} office", "\nA\n", "fixed tail"].map(String::from);
    let mut session = LayoutSession::new(font.clone(), font_size).expect("open layout session");
    let revisions: Vec<_> = [&paragraphs, &paragraphs, &edit]
        .into_iter()
        .map(|input| {
            let snapshot = session
                .layout(input, width, lines_per_page)
                .expect("layout");
            let hits: Vec<Value> = snapshot
                .pages
                .iter()
                .enumerate()
                .flat_map(|(page, placements)| {
                    let snapshot = &snapshot;
                    placements
                        .lines
                        .iter()
                        .enumerate()
                        .flat_map(move |(row, line)| {
                            let width = snapshot.paragraphs[line.paragraph][line.line].width;
                            [-1, 0, width / 2, width, width + 1]
                                .map(|x| json!([page, row, x, snapshot.hit_row(page, row, x)]))
                        })
                })
                .collect();
            json!({ "input": input, "snapshot": snapshot, "hits": hits })
        })
        .collect();
    let physical = physical_revisions(font.clone(), font_size, width, &paragraphs, &edit);
    let doc = ImportedDocument::open(include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/split-runs.docx"
    ))
    .unwrap();
    let (input, spec) = rocx_layout::plain_section(&doc).expect("plain section");
    let imported = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .layout_pages(&input, spec)
        .unwrap();
    let opened = opened_fixture(font.clone(), font_size);
    let working = working_fixture(font.clone(), font_size);
    let sized = sized_fixture(font.clone(), font_size);
    let sections = next_page_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-next-page-sections.docx"
        ),
    );
    let page_numbers = next_page_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-page-numbering-restart.docx"
        ),
    );
    let line_numbers = line_numbering_fixtures(&font, font_size);
    let equal_columns = equal_columns_fixture(
        font.clone(),
        font_size,
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-equal-columns.docx"),
    );
    let column_separator = equal_columns_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-equal-columns-separator.docx"
        ),
    );
    let stories = story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-default-page-stories.docx"
        ),
    );
    let story_links = story_link_fixtures(font.clone(), font_size);
    let variant_links = variant_link_fixture(font.clone(), font_size);
    let aligned_stories = story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-aligned-page-stories.docx"
        ),
    );
    let metadata_stories = story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-metadata-page-stories.docx"
        ),
    );
    let locked_story_cache = story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-page-cache-stories-locked.docx"
        ),
    );
    let unlocked_story_cache = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-page-cache-stories-unlocked.docx"
        ))
        .err()
        .expect("unlocked page cache must be rejected");
    let rejected_story_metadata = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-metadata-page-stories-dirty.docx"
        ))
        .err()
        .expect("dirty margin cache must be rejected");
    let rejected_story_alignment = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-justified-page-stories.docx"
        ))
        .err()
        .expect("justified footer must be rejected");
    let variants = story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-variant-page-stories.docx"
        ),
    );
    let colored_stories = story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-colored-page-stories.docx"
        ),
    );
    let rejected_story_color = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-story-color-cluster-cut.docx"
        ))
        .err()
        .expect("color boundary cutting a shaped cluster must be rejected");
    let odd_section = story_fixture(
        font.clone(),
        font_size,
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-odd-page-section.docx"),
    );
    let lists = decimal_list_fixture(font.clone(), font_size);
    let decimal_start_override = list_fixture(
        &mut LayoutSession::new(font.clone(), font_size).unwrap(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-decimal-start-override.docx"
        ),
    );
    let tables = table_fixture(
        font.clone(),
        font_size,
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-table.docx"),
    );
    let table_span = table_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-horizontal-table-span.docx"
        ),
    );
    let table_headers = table_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-repeated-table-headers.docx"
        ),
    );
    let table_look = table_look_fixture(font.clone(), font_size);
    let table_margins = table_margins_fixture(font.clone(), font_size);
    let default_row_split = default_row_split_fixture(font.clone(), font_size);
    let vertical_table = table_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-vertical-table-merge.docx"
        ),
    );
    let min_table_row = table_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-minimum-table-row-height.docx"
        ),
    );
    let exact_table_row = {
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let fit = table_revision(
            &mut session,
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-exact-table-row-height.docx"
            ),
        );
        let clipping = session.open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-exact-table-row-height-clip.docx"
        )).err().expect("exact row must not clip");
        json!({"fit": fit, "clipping": clipping})
    };
    let aligned_table = {
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let variants = [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-align-left.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-align-center.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-align-right.docx"
            )
            .as_slice(),
        ]
        .map(|input| table_revision(&mut session, input));
        let diagnostic = session
            .open_sized_section_pages(include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-align-height.docx"
            ))
            .err()
            .expect("alignment with an explicit row height must reject");
        json!({"variants": variants, "diagnostic": diagnostic})
    };
    let fragmented_table = {
        let original = include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-table-row-fragments.docx"
        );
        let updated = include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-table-row-fragments-alt.docx"
        );
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        json!([
            table_revision(&mut session, original),
            table_revision(&mut session, updated)
        ])
    };
    let colors = color_fixture(font.clone(), font_size);
    let hyperlinks = hyperlink_fixture(font.clone(), font_size);
    let bookmarks = bookmark_fixture(font.clone(), font_size);
    let bookmark_links = bookmark_links_fixture(font.clone(), font_size, false);
    let point_bookmark_links = bookmark_links_fixture(font.clone(), font_size, true);
    let overlap_bookmark_links = overlap_bookmarks_fixture(font.clone(), font_size);
    let cross_bookmark_links = cross_bookmarks_fixture(font.clone(), font_size);
    let comment_ranges = comment_ranges_fixture(font.clone(), font_size);
    let images = image_fixture(font.clone(), font_size);
    let line_spacing = line_spacing_fixture(font.clone(), font_size);
    let auto_line_spacing = auto_line_spacing_fixture(font.clone(), font_size);
    let inherited_spacing = inherited_spacing_fixture(font.clone(), font_size);
    let underlines = underline_fixture(font.clone(), font_size);
    let tabs = tab_fixture(
        font.clone(),
        font_size,
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-direct-left-tabs.docx"
            ),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-direct-left-tabs-alt.docx"
            ),
        ],
        &[1, 5],
    );
    let aligned_tabs = tab_fixture(
        font.clone(),
        font_size,
        [
            include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-aligned-tabs.docx"),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-aligned-tabs-alt.docx"
            ),
        ],
        &[1, 3, 8, 10],
    );
    let default_tabs = tab_fixture_with_neighbor(
        font.clone(),
        font_size,
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-default-tabs-300.docx"
            ),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-default-tabs-480.docx"
            ),
        ],
        &[1, 3],
        2,
    );
    let decimal_tabs = tab_fixture(
        font.clone(),
        font_size,
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-tab-decimal-witness.docx"
            ),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-tab-decimal-witness-decimal.docx"
            ),
        ],
        &[1, 8],
    );
    let decimal_tab_errors = {
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-tab-decimal-witness-comma.docx"
            ).as_slice(),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-tab-decimal-witness-invalid-field.docx"
            ).as_slice(),
        ]
        .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap())
    };
    let fields = field_fixture(font.clone(), font_size);
    let locked_refs = locked_ref_fixture(font.clone(), font_size);
    let nested_cache = nested_cache_fixture(font.clone(), font_size);
    let complex_fields = read_only_inline_fixture(
        font.clone(),
        font_size,
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-stored-complex-field.docx"
            ),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-stored-complex-field-alt.docx"
            ),
        ],
    );
    let final_text = final_text_fixture(font.clone(), font_size);
    let metadata_fields = read_only_inline_fixture(
        font.clone(),
        font_size,
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-stored-metadata-field.docx"
            ),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-stored-metadata-field-alt.docx"
            ),
        ],
    );
    let metadata_page_error = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-stored-metadata-field-page.docx"
        ))
        .err()
        .expect("unlocked PAGE must not publish geometry");
    let locked_page_fields = read_only_inline_fixture(
        font.clone(),
        font_size,
        [
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-locked-page-field.docx"
            ),
            include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-locked-page-field-alt.docx"
            ),
        ],
    );
    let (controls, dropdowns, multiline_controls) = control_fixtures(font.clone(), font_size);
    let notes = footnote_fixture(font.clone(), font_size);
    let stacked_notes = stacked_notes_fixture(font.clone(), font_size);
    let note_numbering = note_numbering_fixture(font.clone(), font_size);
    let romans = roman_list_fixture(font.clone(), font_size);
    let letters = letter_list_fixture(font.clone(), font_size);
    let bullets = bullet_list_fixture(font.clone(), font_size);
    let nested_lists = {
        let first = include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-two-level-lists.docx"
        );
        let second = include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-two-level-lists-alt.docx"
        );
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        json!([
            list_fixture(&mut session, first),
            list_fixture(&mut session, second)
        ])
    };
    let (deep_lists, deep_list_rejections) = {
        macro_rules! alias_specimen {
            ($mode:literal) => {
                include_bytes!(concat!(
                    "../../../crates/rocx-layout/tests/fixtures/physical-numbering-alias-",
                    $mode,
                    ".docx"
                ))
            };
        }
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let lists = json!([
            list_fixture(
                &mut session,
                include_bytes!(
                    "../../../crates/rocx-layout/tests/fixtures/physical-deep-decimal.docx"
                )
            ),
            list_fixture(
                &mut session,
                include_bytes!(
                    "../../../crates/rocx-layout/tests/fixtures/physical-deep-decimal-alt.docx"
                )
            ),
            list_fixture(&mut session, alias_specimen!("direct")),
            list_fixture(&mut session, alias_specimen!("alias")),
            list_fixture(&mut session, alias_specimen!("override"))
        ]);
        let rejected = [
            alias_specimen!("missing").as_slice(),
            alias_specimen!("loop").as_slice(),
        ]
        .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
        (lists, rejected)
    };
    let keep_next = keep_next_fixture(font.clone(), font_size);
    let numbering_replacements = numbering_replacement_fixture(font.clone(), font_size);
    let mixed_lists = mixed_list_fixture(font.clone(), font_size);
    let numbering_restart = numbering_restart_fixture(font.clone(), font_size);
    let catalog_bullets = catalog_bullet_fixture(font.clone(), font_size);
    let multilevel_overrides = multilevel_override_fixture(font.clone(), font_size);
    let list_suffixes = list_suffix_fixture(font.clone(), font_size);
    let associated_heading = numbering_heading_fixture(font.clone(), font_size);
    let numbering_alignment = numbering_alignment_fixture(font.clone(), font_size);
    let numbering_punctuation = numbering_punctuation_fixture(font.clone(), font_size);
    let nested_list_gutters = nested_list_gutter_fixture(font.clone(), font_size);
    let numbered_table_cells = numbered_table_fixture(font.clone(), font_size);
    let numbered_margin_story = numbered_margin_fixture(font.clone(), font_size);
    let catalog_indent_only = catalog_indent_only_fixture(font.clone(), font_size);
    let catalog_oblique = catalog_oblique_fixture(font.clone());
    let widow_control = {
        let input = include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-widow-control.docx"
        );
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let source = session.open_sized_section_pages(input).unwrap();
        let warm = session.open_sized_section_pages(input).unwrap();
        json!({
            "cold": physical_result(source.geometry()),
            "warm": physical_result(warm.geometry()),
        })
    };
    let indented = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-indents.docx"
        ))
        .unwrap();
    let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
    let formatted = session
        .open_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-formatted.docx"
        ))
        .expect("open formatted fixture");
    let kept = LayoutSession::new(font.clone(), font_size)
        .unwrap()
        .open_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-keep-lines.docx"
        ))
        .unwrap();
    let writer_corpus = writer_corpus(font.clone(), font_size);
    let writer_inherited_fonts = writer_inherited_fonts(font.clone(), font_size);
    let ellipses = ellipse_fixture(font.clone(), font_size);
    let fraction = fraction_fixture(font.clone(), font_size);
    let charts = column_chart_fixture(font.clone(), font_size);
    let labeled_shapes = labeled_shape_fixture(font.clone(), font_size);
    let floating_boxes = floating_text_box_fixture(font.clone(), font_size);
    let direct_fonts = direct_font_fixture(font.clone(), font_size, false);
    let inherited_fonts = direct_font_fixture(font.clone(), font_size, true);
    let sectioned_fonts = sectioned_font_fixture(font.clone(), font_size);
    let named_stories = named_story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-page-stories.docx"
        ),
        8,
    );
    let named_spacing = named_story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-inherited-spacing-inherited.docx"
        ),
        4,
    );
    let named_spacing_control = named_story_fixture(
        font.clone(),
        font_size,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-inherited-spacing-control.docx"
        ),
        4,
    );
    let named_script_sizes = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-script-size-control.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-script-size-defaults.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-script-size-style.docx"
        )
        .as_slice(),
    ]
    .map(|input| named_story_fixture(font.clone(), font_size, input, 8));
    let named_language = named_language_fixture(font_size);
    let named_theme = named_theme_fixture(font_size);
    let inline_break = trailing_page_break_fixture(font.clone(), font_size);
    let justification = justification_fixture(font.clone(), font_size);
    let borders = {
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let opened = session
            .open_sized_section_pages(include_bytes!(
                "../../../crates/rocx-layout/tests/fixtures/physical-page-borders.docx"
            ))
            .unwrap();
        let geometry = opened.geometry();
        let paint: Vec<_> = (0..geometry.rows.len())
            .map(|page| geometry.page_borders(page).unwrap())
            .collect();
        let caret = geometry
            .caret_box(
                TextPoint {
                    paragraph: 4,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let export = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let rejected = [
            (
                "-art",
                include_bytes!(
                    "../../../crates/rocx-layout/tests/fixtures/physical-page-borders-art.docx"
                )
                .as_slice(),
            ),
            (
                "-header",
                include_bytes!(
                    "../../../crates/rocx-layout/tests/fixtures/physical-page-borders-header.docx"
                )
                .as_slice(),
            ),
        ]
        .map(|(suffix, bytes)| {
            (
                suffix,
                session.open_sized_section_pages(bytes).err().unwrap(),
            )
        });
        json!({ "snapshot": physical_result(geometry), "paint": paint, "export": export, "rejected": rejected })
    };
    let breaks = LayoutSession::new(font, font_size)
        .unwrap()
        .open_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-page-breaks.docx"
        ))
        .unwrap();
    let first_after_break = &breaks.geometry().rows[1][0];
    let break_export = breaks
        .preview_insert(1, first_after_break.x, first_after_break.top, "X")
        .unwrap();
    // Keep the report flat while bounding the expansion depth of each json! group.
    let groups = [
        json!({
            "fontSize": font_size, "width": width, "linesPerPage": lines_per_page,
            "revisions": revisions, "physical": physical,
            "imported": { "paragraphs": input, "spec": page_spec(spec), "snapshot": physical_result(&imported) },
            "opened": opened,
            "working": working,
            "sized": sized,
            "sections": sections,
            "pageNumbers": page_numbers,
            "lineNumbers": line_numbers,
            "equalColumns": equal_columns,
            "columnSeparator": column_separator,
            "stories": stories,
            "storyLinks": story_links,
            "variantLinks": variant_links,
            "alignedStories": aligned_stories,
            "metadataStories": metadata_stories,
            "lockedStoryCache": locked_story_cache,
            "unlockedStoryCache": unlocked_story_cache,
            "rejectedStoryMetadata": rejected_story_metadata,
            "rejectedStoryAlignment": rejected_story_alignment,
            "coloredStories": colored_stories,
            "rejectedStoryColor": rejected_story_color,
            "variants": variants,
            "oddSection": odd_section,
            "borders": borders,
            "lists": lists,
            "decimalStartOverride": decimal_start_override,
            "tables": tables,
            "tableSpan": table_span,
            "tableHeaders": table_headers,
            "tableLook": table_look,
            "tableMargins": table_margins,
            "defaultRowSplit": default_row_split,
            "verticalTable": vertical_table,
            "minTableRow": min_table_row,
            "exactTableRow": exact_table_row,
            "alignedTable": aligned_table,
            "fragmentedTable": fragmented_table,
        }),
        json!({
            "colors": colors,
            "hyperlinks": hyperlinks,
            "bookmarks": bookmarks,
            "bookmarkLinks": bookmark_links,
            "pointBookmarkLinks": point_bookmark_links,
            "overlapBookmarkLinks": overlap_bookmark_links,
            "crossBookmarkLinks": cross_bookmark_links,
            "commentRanges": comment_ranges,
            "images": images,
            "lineSpacing": line_spacing,
            "autoLineSpacing": auto_line_spacing,
            "inheritedSpacing": inherited_spacing,
            "underlines": underlines,
            "tabs": tabs,
            "alignedTabs": aligned_tabs,
            "defaultTabs": default_tabs,
            "decimalTabs": decimal_tabs,
            "decimalTabErrors": decimal_tab_errors,
            "fields": fields,
            "lockedRefs": locked_refs,
            "nestedCache": nested_cache,
            "complexFields": complex_fields,
            "metadataFields": metadata_fields,
            "lockedPageFields": locked_page_fields,
            "metadataPageError": metadata_page_error,
            "finalText": final_text,
            "controls": controls,
            "lockedWeight": locked_weight_control::report(),
            "formatRevision": format_revision::report(),
            "weightedTable": weighted_table::report(),
            "dropdowns": dropdowns,
            "multilineControls": multiline_controls,
            "notes": notes,
            "stackedNotes": stacked_notes,
            "noteNumbering": note_numbering,
            "romans": romans,
            "letters": letters,
            "bullets": bullets,
            "nestedLists": nested_lists,
            "deepLists": deep_lists,
            "deepListRejections": deep_list_rejections,
            "numberingReplacements": numbering_replacements,
            "mixedLists": mixed_lists,
            "numberingRestart": numbering_restart,
            "catalogBullets": catalog_bullets,
            "multilevelOverrides": multilevel_overrides,
            "listSuffixes": list_suffixes,
            "associatedHeading": associated_heading,
            "numberingAlignment": numbering_alignment,
            "numberingPunctuation": numbering_punctuation,
            "nestedListGutters": nested_list_gutters,
            "numberedTableCells": numbered_table_cells,
            "numberedMarginStory": numbered_margin_story,
            "catalogIndentOnly": catalog_indent_only,
            "catalogOblique": catalog_oblique,
        }),
        json!({
            "writerCorpus": writer_corpus,
            "writerInheritedFonts": writer_inherited_fonts,
            "ellipses": ellipses,
            "fraction": fraction,
            "charts": charts,
            "labeledShapes": labeled_shapes,
            "floatingBoxes": floating_boxes,
            "directFonts": direct_fonts,
            "inheritedFonts": inherited_fonts,
            "sectionedFonts": sectioned_fonts,
            "namedStories": named_stories,
            "namedSpacing": named_spacing,
            "namedSpacingControl": named_spacing_control,
            "namedScriptSizes": named_script_sizes,
            "namedLanguage": named_language,
            "namedTheme": named_theme,
            "inlineBreak": inline_break,
            "justification": justification,
            "keepNext": keep_next,
            "widowControl": widow_control,
            "pageBreaks": { "snapshot": physical_result(breaks.geometry()), "export": break_export },
            "keepLines": physical_result(kept.geometry()),
            "formatted": {"spec": page_spec(formatted.spec()), "snapshot": physical_result(formatted.geometry())},
            "indented": {"spec": page_spec(indented.spec()), "snapshot":physical_result(indented.geometry())},
            "navigation": vertical_fixture(&mut session),
        }),
    ];
    let mut report = serde_json::Map::new();
    for group in groups {
        let Value::Object(group) = group else {
            unreachable!("fixture report groups are JSON objects")
        };
        for (key, value) in group {
            assert!(!report.contains_key(&key), "duplicate fixture key: {key}");
            report.insert(key, value);
        }
    }
    println!("{}", Value::Object(report));
}

fn footnote_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let sources = [
        &include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-direct-footnote.docx")
            [..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-direct-footnote-long.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-footnote-paragraphs.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-footnote-hard-break.docx"
        )[..],
    ];
    footnote_revisions(font, font_size, &sources)
}

fn stacked_notes_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let sources = [
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-multiple-footnotes.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-multiple-footnotes-repaint.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-multiple-footnotes-spill.docx"
        )[..],
    ];
    footnote_revisions(font, font_size, &sources)
}

fn note_numbering_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! source {
        ($suffix:literal) => {
            &include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-footnote-numbering-",
                $suffix,
                ".docx"
            ))[..]
        };
    }
    let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
    let errors = [
        source!("overflow"),
        source!("roman-range"),
        source!("wide-marker"),
        source!("restart"),
    ]
    .map(|input| {
        session
            .open_sized_section_pages(input)
            .err()
            .expect("invalid numbering should be rejected")
    });
    let revisions = footnote_revisions(
        font,
        font_size,
        &[
            source!("decimal"),
            source!("lower-roman"),
            source!("upper-roman"),
        ],
    );
    json!({"errors": errors, "revisions": revisions})
}

fn footnote_revisions(font: Vec<u8>, font_size: i32, sources: &[&[u8]]) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let revisions: Vec<_> = sources
        .iter()
        .map(|&source| {
            let opened = session.open_sized_section_pages(source).unwrap();
            let geometry = opened.geometry();
            let notes: Vec<_> = (0..geometry.rows.len())
                .map(|page| geometry.page_footnote(page))
                .collect();
            let all: Vec<_> = (0..geometry.rows.len()).map(|page| geometry.page_footnotes(page).unwrap()).collect();
            let caret = geometry
                .caret_box(
                    TextPoint {
                        paragraph: 2,
                        offset: 2,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            let export = opened
                .preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap();
            json!({ "snapshot": physical_result(geometry), "notes": notes, "all": all, "export": export })
        })
        .collect();
    json!(revisions)
}

fn field_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let sources = [
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-stored-simple-field.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-stored-simple-field-alt.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-stored-simple-field-title.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-stored-simple-field-locked-page.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-stored-simple-field-locked-numpages.docx"
        )[..],
    ];
    read_only_inline_fixture(font, font_size, sources)
}

fn locked_ref_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! ref_docx {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-locked-ref-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
    let rejected = [
        ref_docx!("unlocked"),
        ref_docx!("dirty"),
        ref_docx!("switch"),
    ]
    .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    let revisions = read_only_inline_fixture_at(
        font,
        font_size,
        [
            ref_docx!("simple"),
            ref_docx!("complex"),
            ref_docx!("unresolved"),
        ],
        (1, 4, 16),
    );
    json!({ "revisions": revisions, "rejected": rejected })
}

fn nested_cache_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($prefix:literal, $case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-nested-",
                $prefix,
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let probe = |input: &[u8], rejected: &[&[u8]]| {
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let rejected: Vec<_> = rejected
            .iter()
            .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap())
            .collect();
        let opened = session.open_sized_section_pages(input).unwrap();
        let colors = opened.geometry().page_glyph_colors(0).unwrap();
        let result = read_only_inline_fixture_at(font.clone(), font_size, [input], (0, 2, 6));
        json!({"rejected": rejected, "colors": colors, "result": result[0]})
    };
    json!({
        "simple": probe(specimen!("cache-", "nested"), &[
            specimen!("cache-", "dirty"), specimen!("cache-", "unlocked"),
            specimen!("cache-", "toc"), specimen!("cache-", "raw"), specimen!("cache-", "deep"),
        ]),
        "complex": probe(specimen!("complex-cache-", "nested"), &[
            specimen!("complex-cache-", "dirty"), specimen!("complex-cache-", "unlocked"),
            specimen!("complex-cache-", "missing-inner-end"),
        ]),
    })
}

fn final_text_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let sources = [
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-final-text-revisions.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-final-text-revisions-alt.docx"
        )[..],
    ];
    read_only_inline_fixture(font, font_size, sources)
}

fn control_fixtures(font: Vec<u8>, font_size: i32) -> (Value, Value, Value) {
    let plain = [
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-plain-text-control.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-plain-text-control-alt.docx"
        )[..],
    ];
    let dropdown = [
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-dropdown-control.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-dropdown-control-alt.docx"
        )[..],
    ];
    let multiline = [
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-multiline-control.docx"
        )[..],
        &include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-multiline-control-alt.docx"
        )[..],
    ];
    (
        read_only_inline_fixture(font.clone(), font_size, plain),
        read_only_inline_fixture(font.clone(), font_size, dropdown),
        read_only_inline_fixture(font, font_size, multiline),
    )
}

fn read_only_inline_fixture<const N: usize>(
    font: Vec<u8>,
    font_size: i32,
    sources: [&[u8]; N],
) -> Value {
    read_only_inline_fixture_at(font, font_size, sources, (0, 4, 15))
}

fn read_only_inline_fixture_at<const N: usize>(
    font: Vec<u8>,
    font_size: i32,
    sources: [&[u8]; N],
    range: (usize, u32, u32),
) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let revisions: Vec<_> = sources
        .into_iter()
        .map(|input| {
            let opened = session.open_sized_section_pages(input).unwrap();
            let geometry = opened.geometry();
            let point = |offset| TextPoint {
                paragraph: range.0,
                offset,
            };
            let regions = geometry.selection_rects(point(range.1), point(range.2));
            let caret = geometry
                .caret_box(
                    TextPoint {
                        paragraph: range.0 + 1,
                        offset: 2,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            let export = opened
                .preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap();
            json!({ "snapshot": physical_result(geometry), "regions": regions, "export": export })
        })
        .collect();
    json!(revisions)
}

fn tab_fixture(font: Vec<u8>, font_size: i32, sources: [&[u8]; 2], offsets: &[u32]) -> Value {
    tab_fixture_with_neighbor(font, font_size, sources, offsets, 1)
}

fn tab_fixture_with_neighbor(
    font: Vec<u8>,
    font_size: i32,
    sources: [&[u8]; 2],
    offsets: &[u32],
    neighbor: usize,
) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let revisions: Vec<_> = sources
        .into_iter()
        .map(|input| {
            let opened = session.open_sized_section_pages(input).unwrap();
            let geometry = opened.geometry();
            let point = |offset| TextPoint {
                paragraph: 0,
                offset,
            };
            let ranges: Vec<_> = offsets
                .iter()
                .map(|&offset| geometry.selection_rects(point(offset), point(offset + 1)))
                .collect();
            let caret = geometry
                .caret_box(
                    TextPoint {
                        paragraph: neighbor,
                        offset: 2,
                    },
                    Affinity::Downstream,
                )
                .unwrap();
            let export = opened
                .preview_insert(caret.page, caret.x, caret.top, "!")
                .unwrap();
            json!({ "snapshot": physical_result(geometry), "ranges": ranges, "export": export })
        })
        .collect();
    json!(revisions)
}

fn underline_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let original = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-direct-underlines.docx"
    );
    let plain = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-direct-underlines-plain.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let initial = session.open_sized_section_pages(plain).unwrap();
    let edited = session.open_sized_section_pages(original).unwrap();
    let describe = |geometry: &PhysicalSnapshot| {
        let pages: Vec<_> = (0..geometry.rows.len())
            .map(|page| geometry.page_underlines(page).unwrap())
            .collect();
        json!({ "snapshot": physical_result(geometry), "pages": pages })
    };
    let caret = edited
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = edited
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({ "plain": describe(initial.geometry()), "decorated": describe(edited.geometry()), "export": export })
}

fn line_spacing_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let input = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-minimum-line-spacing.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let source = session.open_sized_pages(input).unwrap();
    let geometry = source.geometry();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = source
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({"snapshot": physical_result(geometry), "export": export})
}

fn auto_line_spacing_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let single = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-auto-line-spacing-single.docx"
    );
    let multiple = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-auto-line-spacing-multiple.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let first = session.open_sized_pages(single).unwrap();
    let second = session.open_sized_pages(multiple).unwrap();
    let warm = session.open_sized_pages(multiple).unwrap();
    let geometry = second.geometry();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = second
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let rejected = session.open_sized_section_pages(multiple).err().unwrap();
    let snapshots = [
        first.geometry().as_ref(),
        geometry.as_ref(),
        warm.geometry().as_ref(),
    ]
    .map(physical_result);
    json!({
        "snapshots": snapshots, "export": export, "rejected": rejected,
    })
}

fn inherited_spacing_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let control = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inherited-spacing-control.docx"
    );
    let input = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inherited-spacing-inherited.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let before = session.open_sized_section_pages(control).unwrap();
    let inherited = session.open_sized_section_pages(input).unwrap();
    let caret = inherited
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 4,
                offset: 6,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = inherited
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let edited = session.open_sized_section_pages(&export).unwrap();
    let snapshots = [before.geometry(), inherited.geometry(), edited.geometry()]
        .map(|geometry| physical_result(geometry));
    json!({"snapshots": snapshots, "export": export})
}

fn image_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let original =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inline-png.docx");
    let alternate = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-png-alternate.docx"
    );
    let jpeg =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inline-jpeg.docx");
    let wrong_mime = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-jpeg-wrong-mime.docx"
    );
    let truncated = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-jpeg-truncated.docx"
    );
    let gif = include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inline-gif.docx");
    let gif_animated = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-gif-animated.docx"
    );
    let gif_truncated = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-gif-truncated.docx"
    );
    let gif_wrong_mime = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-gif-wrong-mime.docx"
    );
    let bmp = include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inline-bmp.docx");
    let bmp_truncated = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-bmp-truncated.docx"
    );
    let bmp_wrong_mime = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-bmp-wrong-mime.docx"
    );
    let tiff =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inline-tiff.docx");
    let tiff_truncated = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-tiff-truncated.docx"
    );
    let tiff_wrong_mime = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-tiff-wrong-mime.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let first = session.open_sized_section_pages(original).unwrap();
    let second = session.open_sized_section_pages(alternate).unwrap();
    let jpeg_errors = [wrong_mime.as_slice(), truncated.as_slice()]
        .map(|input| session.open_sized_section_pages(input).err().unwrap());
    let jpeg = session.open_sized_section_pages(jpeg).unwrap();
    let gif_errors = [
        gif_animated.as_slice(),
        gif_truncated.as_slice(),
        gif_wrong_mime.as_slice(),
    ]
    .map(|input| session.open_sized_section_pages(input).err().unwrap());
    let gif = session.open_sized_section_pages(gif).unwrap();
    let gif_svg = rocx_render::PagePainter::default()
        .paint_page_svg(&session, gif.geometry(), 1)
        .unwrap();
    let bmp_errors = [bmp_truncated.as_slice(), bmp_wrong_mime.as_slice()]
        .map(|input| session.open_sized_section_pages(input).err().unwrap());
    let bmp = session.open_sized_section_pages(bmp).unwrap();
    let bmp_svg = rocx_render::PagePainter::default()
        .paint_page_svg(&session, bmp.geometry(), 1)
        .unwrap();
    let tiff_errors = [tiff_truncated.as_slice(), tiff_wrong_mime.as_slice()]
        .map(|input| session.open_sized_section_pages(input).err().unwrap());
    let tiff = session.open_sized_section_pages(tiff).unwrap();
    let tiff_svg = rocx_render::PagePainter::default()
        .paint_page_svg(&session, tiff.geometry(), 1)
        .unwrap();
    let crop_error = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inline-crop-empty.docx"
    );
    let crop_errors = [session.open_sized_section_pages(crop_error).err().unwrap()];
    let crop = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-crop.docx"
        ))
        .unwrap();
    let crop_svg = rocx_render::PagePainter::default()
        .paint_page_svg(&session, crop.geometry(), 1)
        .unwrap();
    let flip_errors = [session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-flip-with-crop.docx"
        ))
        .err()
        .unwrap()];
    let flips = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-flip-horizontal.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-flip-vertical.docx"
        )
        .as_slice(),
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inline-flip-off.docx")
            .as_slice(),
    ]
    .map(|input| session.open_sized_section_pages(input).unwrap());
    macro_rules! rotation_docx {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-inline-rotation-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let rotations = [
        rotation_docx!("zero"),
        rotation_docx!("quarter"),
        rotation_docx!("half"),
        rotation_docx!("three-quarter"),
    ]
    .map(|input| session.open_sized_section_pages(input).unwrap());
    let rotation_errors = [
        rotation_docx!("diagonal"),
        rotation_docx!("non-square"),
        rotation_docx!("with-crop"),
        rotation_docx!("with-flip"),
    ]
    .map(|input| session.open_sized_section_pages(input).err().unwrap());
    session.clear_caches();
    let linked_pictures = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-plain.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-linked.docx"
        )
        .as_slice(),
    ]
    .map(|input| session.open_sized_section_pages(input).unwrap());
    let linked_picture_errors = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-mixed.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-non-http.docx"
        )
        .as_slice(),
    ]
    .map(|input| session.open_sized_section_pages(input).err().unwrap());
    let describe = |geometry: &PhysicalSnapshot| {
        let pages: Vec<_> = (0..geometry.rows.len())
            .map(|page| geometry.page_images(page).unwrap())
            .collect();
        let image = &pages[1][0];
        json!({"snapshot": physical_result(geometry), "pages": pages,
            "bytes": geometry.image_bytes(&image.part_name).unwrap(),
            "paint": geometry.image_paint(&image.part_name).unwrap()})
    };
    let edit = |source: &rocx_layout::SectionedPages| {
        let caret = source
            .geometry()
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        source
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap()
    };
    json!({"first": describe(first.geometry()), "second": describe(second.geometry()), "export": edit(&first),
        "jpeg": describe(jpeg.geometry()), "jpegErrors": jpeg_errors, "jpegExport": edit(&jpeg),
        "gif": describe(gif.geometry()), "gifErrors": gif_errors, "gifExport": edit(&gif), "gifSvg": gif_svg,
        "bmp": describe(bmp.geometry()), "bmpErrors": bmp_errors, "bmpExport": edit(&bmp), "bmpSvg": bmp_svg,
        "tiff": describe(tiff.geometry()), "tiffErrors": tiff_errors, "tiffExport": edit(&tiff), "tiffSvg": tiff_svg,
        "crop": describe(crop.geometry()), "cropErrors": crop_errors, "cropExport": edit(&crop), "cropSvg": crop_svg,
        "flipErrors": flip_errors,
        "flipAndRotation": flips.iter().chain(rotations.iter()).map(|f| json!({
            "geometry": describe(f.geometry()),
            "export": edit(f),
            "svg": rocx_render::PagePainter::default().paint_page_svg(&session, f.geometry(), 1).unwrap()
        })).collect::<Vec<_>>(), "rotationErrors": rotation_errors,
        "linkedPictures": linked_pictures.iter().map(|doc| json!({
            "geometry": describe(doc.geometry()),
            "export": edit(doc)
        })).collect::<Vec<_>>(), "linkedPictureErrors": linked_picture_errors,
    })
}

fn catalog_bullet_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("bullets"), specimen!("bullets-tab-480")]
        .map(|bytes| list_fixture_at(&mut session, bytes, 1));
    let rejected = [specimen!("deep"), specimen!("replacement")]
        .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    let replacement = list_fixture_at(&mut session, specimen!("replacement-ascii"), 0);
    json!({"cases": cases, "rejected": rejected, "replacement": replacement})
}

fn list_suffix_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-list-suffix-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    json!(
        [specimen!("tab"), specimen!("space"), specimen!("nothing")]
            .map(|bytes| list_fixture(&mut session, bytes))
    )
}

fn catalog_oblique_fixture(font: Vec<u8>) -> Value {
    let mut session = LayoutSession::with_numbering_oblique(
        font,
        include_bytes!("../../../crates/rocx-layout/tests/fonts/DejaVuSans-Oblique-subset.ttf")
            .to_vec(),
    )
    .unwrap();
    list_fixture(
        &mut session,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-deep-wide.docx"
        ),
    )
}

fn catalog_indent_only_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let case = list_fixture(
        &mut session,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-deep-wide-unstyled.docx"
        ),
    );
    let rejection = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-deep-wide.docx"
        ))
        .err()
        .unwrap();
    json!({"case": case, "rejection": rejection})
}

fn nested_list_gutter_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-nested-list-gutters-base.docx").as_slice(),
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-nested-list-gutters-replacement.docx").as_slice(),
    ];
    json!(cases.map(|bytes| list_fixture(&mut session, bytes)))
}

fn numbering_punctuation_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let current = list_fixture(
        &mut session,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-numbering-punctuation-current.docx"
        ),
    );
    let rejection = session.open_sized_section_pages(include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-numbering-punctuation-ancestor.docx"
    )).err().unwrap();
    json!({"current": current, "rejection": rejection})
}

fn numbering_alignment_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-numbering-alignment-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("left"), specimen!("center"), specimen!("right")]
        .map(|bytes| list_fixture(&mut session, bytes));
    let rejection = session
        .open_sized_section_pages(specimen!("outside"))
        .err()
        .unwrap();
    json!({"cases": cases, "rejection": rejection})
}

fn numbering_heading_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-numbering-heading-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("implicit"), specimen!("associated")]
        .map(|bytes| list_fixture(&mut session, bytes));
    let rejection = session
        .open_sized_section_pages(specimen!("missing"))
        .err()
        .unwrap();
    json!({"cases": cases, "rejection": rejection})
}

fn multilevel_override_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-multilevel-overrides-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("ordered"), specimen!("reordered")]
        .map(|bytes| list_fixture(&mut session, bytes));
    let rejected = session
        .open_sized_section_pages(specimen!("duplicate"))
        .err()
        .unwrap();
    json!({"cases": cases, "rejected": rejected})
}

fn numbering_restart_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-numbering-restart-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let list = list_fixture(&mut session, specimen!("never"));
    let custom = list_fixture(&mut session, specimen!("custom"));
    let rejected = [specimen!("invalid"), specimen!("missing-parent")]
        .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    json!({"list": list, "custom": custom, "rejected": rejected})
}

fn mixed_list_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-mixed-list-labels-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [
        specimen!("mixed"),
        specimen!("legal"),
        specimen!("explicit-false"),
    ]
    .map(|bytes| list_fixture(&mut session, bytes));
    let rejection = session
        .open_sized_section_pages(specimen!("forward-reference"))
        .err()
        .unwrap();
    json!({"cases": cases, "rejection": rejection})
}

fn numbering_replacement_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-numbering-level-replacement-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [
        specimen!("plain"),
        specimen!("replacement"),
        specimen!("start"),
    ]
    .map(|bytes| list_fixture(&mut session, bytes));
    let rejection = session
        .open_sized_section_pages(specimen!("mismatched-level"))
        .err()
        .unwrap();
    json!({"cases": cases, "rejection": rejection})
}

fn floating_text_box_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-floating-textbox-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("normal"), specimen!("short")].map(|bytes| {
        let source = session.open_sized_section_pages(bytes).unwrap();
        let g = source.geometry();
        let pages: Vec<_> = (0..g.rows.len())
            .map(|i| g.page_text_boxes(i).unwrap())
            .collect();
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 0,
                    offset: 1,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let edit = source
            .preview_insert(caret.page, caret.x, caret.top, &" Alpha".repeat(24))
            .unwrap();
        let moved = session.open_sized_section_pages(&edit).unwrap();
        let new_page = moved
            .geometry()
            .caret_box(
                TextPoint {
                    paragraph: 6,
                    offset: 0,
                },
                Affinity::Downstream,
            )
            .unwrap()
            .page;
        json!({"pages": pages, "export": edit, "newPage": new_page})
    });
    let rejected = [
        specimen!("behind"),
        specimen!("square"),
        specimen!("beyond-page"),
    ]
    .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    json!({"cases": cases, "rejected": rejected})
}

fn labeled_shape_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-labeled-shape-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("rectangle"), specimen!("ellipse"), specimen!("textbox-wide"), specimen!("textbox-mixed")].map(|bytes| {
        let source = session.open_sized_section_pages(bytes).unwrap();
        let g = source.geometry();
        let pages: Vec<_> = (0..g.rows.len()).map(|i| json!({
            "shapes": g.page_labeled_shapes(i).unwrap(),
            "boxes": g.page_text_boxes(i).unwrap(),
        })).collect();
        let caret = g.caret_box(TextPoint { paragraph: 2, offset: 2 }, Affinity::Downstream).unwrap();
        json!({"pages": pages, "export": source.preview_insert(caret.page, caret.x, caret.top, "!").unwrap()})
    });
    let rejected = [
        specimen!("textbox-tiny"),
        specimen!("textbox"),
        specimen!("floating"),
        specimen!("oversize"),
    ]
    .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    json!({"cases": cases, "rejected": rejected})
}

fn column_chart_fixture(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! specimen {
        ($case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-column-chart-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [specimen!("positive"), specimen!("negative"), specimen!("fractional"), specimen!("wider"), specimen!("zero")].map(|bytes| {
        let source = session.open_sized_section_pages(bytes).unwrap();
        let g = source.geometry();
        let pages: Vec<_> = (0..g.rows.len()).map(|i| g.page_charts(i).unwrap()).collect();
        let caret = g.caret_box(TextPoint { paragraph: 2, offset: 2 }, Affinity::Downstream).unwrap();
        json!({"pages": pages, "export": source.preview_insert(caret.page, caret.x, caret.top, "!").unwrap()})
    });
    let rejected = [
        specimen!("precision"),
        specimen!("axis-mismatch"),
        specimen!("tiny"),
    ]
    .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    json!({"cases": cases, "rejected": rejected})
}

fn fraction_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-math-fraction-stacked.docx"
        ))
        .unwrap();
    let g = opened.geometry();
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let rejected = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-math-fraction-linear.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-math-fraction-mixed.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-math-fraction-small.docx"
        )
        .as_slice(),
    ]
    .map(|input| session.open_sized_section_pages(input).err().unwrap());
    json!({"pages": (0..g.rows.len()).map(|page| g.page_fractions(page).unwrap()).collect::<Vec<_>>(),
        "export": export, "rejected": rejected})
}

fn ellipse_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let cases = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-ellipse-fit.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-ellipse-recolor.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-inline-ellipse-spill.docx"
        )
        .as_slice(),
    ]
    .map(|bytes| {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let ellipses: Vec<_> = (0..g.rows.len())
            .map(|i| g.page_ellipses(i).unwrap())
            .collect();
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        json!({"snapshot": physical_result(g), "ellipses": ellipses,
            "export": opened.preview_insert(caret.page, caret.x, caret.top, "!").unwrap()})
    });
    let rejected = session.open_sized_section_pages(include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.docx"
    )).err().unwrap();
    json!({"cases": cases, "rejected": rejected})
}

fn hyperlink_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let first =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-direct-hyperlink.docx");
    let alternate = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-direct-hyperlink-alternate.docx"
    );
    let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
    let first = session.open_sized_section_pages(first).unwrap();
    let alternate = session.open_sized_section_pages(alternate).unwrap();
    let describe = |geometry: &PhysicalSnapshot| {
        let pages: Vec<_> = (0..geometry.rows.len())
            .map(|page| geometry.page_links(page).unwrap())
            .collect();
        json!({"snapshot": physical_result(geometry), "pages": pages})
    };
    let caret = first
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = first
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let line = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-break-line.docx"
        ))
        .unwrap();
    let line_caret = line
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let rejected = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-break-page.docx"
        ))
        .err()
        .unwrap();
    session.clear_caches();
    let tab = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-tab-left.docx"
        ))
        .unwrap();
    let tab_caret = tab
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let tab_errors = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-tab-unset.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-hyperlink-tab-right.docx"
        )
        .as_slice(),
    ]
    .map(|input| session.open_sized_section_pages(input).err().unwrap());
    json!({
        "first": describe(first.geometry()), "alternate": describe(alternate.geometry()), "export": export,
        "line": describe(line.geometry()), "rejected": rejected,
        "lineExport": line.preview_insert(line_caret.page, line_caret.x, line_caret.top, "!").unwrap(),
        "tab": describe(tab.geometry()), "tabErrors": tab_errors,
        "tabExport": tab.preview_insert(tab_caret.page, tab_caret.x, tab_caret.top, "!").unwrap(),
    })
}

fn bookmark_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let input =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-direct-bookmark.docx");
    let unmatched = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-direct-bookmark-unmatched.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let opened = session.open_sized_section_pages(input).unwrap();
    let geometry = opened.geometry();
    let rejected = session.open_sized_section_pages(unmatched).err().unwrap();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({
        "snapshot": physical_result(geometry),
        "ranges": geometry.bookmarks(),
        "rejected": rejected,
        "export": export
    })
}

fn bookmark_links_fixture(font: Vec<u8>, font_size: i32, point: bool) -> Value {
    let input = if point {
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-bookmark-link-point.docx"
        )
        .as_slice()
    } else {
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-bookmark-link.docx")
            .as_slice()
    };
    let unresolved = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-bookmark-link-unresolved.docx"
    );
    let cluster = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-bookmark-link-cluster.docx"
    );
    let point_cluster = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-bookmark-link-point-cluster.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let source = session.open_sized_section_pages(input).unwrap();
    let geometry = source.geometry();
    let rejected = [
        unresolved.as_slice(),
        if point {
            point_cluster.as_slice()
        } else {
            cluster.as_slice()
        },
    ]
    .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = source
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({
        "snapshot": physical_result(geometry),
        "links": geometry.bookmark_links(),
        "rejected": rejected,
        "export": export
    })
}

fn overlap_bookmarks_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let samples = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-bookmarks-overlap.docx"
        )
        .as_slice(),
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-bookmarks-nested.docx")
            .as_slice(),
    ]
    .map(|bytes| {
        let source = session.open_sized_section_pages(bytes).unwrap();
        let g = source.geometry();
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        json!({
            "snapshot": physical_result(g), "links": g.bookmark_links(), "bookmarks": g.bookmarks(),
            "export": source.preview_insert(caret.page, caret.x, caret.top, "!").unwrap(),
        })
    });
    json!(samples)
}

fn cross_bookmarks_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let source = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-cross-bookmarks.docx"
        ))
        .unwrap();
    let rejected = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-cross-bookmarks-unmatched.docx"
        ))
        .err()
        .unwrap();
    let g = source.geometry();
    let rects = g
        .bookmarks()
        .iter()
        .map(|range| {
            g.selection_rects(
                TextPoint {
                    paragraph: range.paragraph,
                    offset: range.start,
                },
                TextPoint {
                    paragraph: range.end_paragraph.unwrap(),
                    offset: range.end,
                },
            )
        })
        .collect::<Vec<_>>();
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    json!({
        "snapshot": physical_result(g), "links": g.bookmark_links(), "bookmarks": g.bookmarks(),
        "rects": rects, "rejected": rejected,
        "export": source.preview_insert(caret.page, caret.x, caret.top, "!").unwrap()
    })
}

fn comment_ranges_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let samples = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-comment-ranges-simple.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-comment-ranges-rich.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-comment-ranges-metadata.docx"
        )
        .as_slice(),
    ]
    .map(|bytes| {
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        json!({
            "snapshot": physical_result(g),
            "ranges": g.comment_ranges(),
            "export": opened.preview_insert(caret.page, caret.x, caret.top, "!").unwrap(),
        })
    });
    let rejected = [
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-comment-ranges-bad-reference.docx"
        )
        .as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-comment-ranges-cluster.docx"
        )
        .as_slice(),
    ]
    .map(|bytes| session.open_sized_section_pages(bytes).err().unwrap());
    let cross = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-cross-comments-linked.docx"
        ))
        .unwrap();
    let g = cross.geometry();
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 5,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let cross_rejected = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-cross-comments-section.docx"
        ))
        .err()
        .unwrap();
    json!({ "samples": samples, "rejected": rejected,
        "cross": { "ranges": g.comment_ranges(), "export": cross.preview_insert(caret.page, caret.x, caret.top, "!").unwrap(), "rejected": cross_rejected }
    })
}

fn color_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let source = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-direct-run-colors.docx"
    );
    let alternate = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-direct-run-colors-alternate.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let first = session.open_sized_section_pages(source).unwrap();
    let second = session.open_sized_section_pages(alternate).unwrap();
    let describe = |geometry: &PhysicalSnapshot| {
        let pages: Vec<_> = (0..geometry.rows.len())
            .map(|page| geometry.page_glyph_colors(page).unwrap())
            .collect();
        json!({"snapshot": physical_result(geometry), "pages": pages})
    };
    let caret = first
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = first
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({"first": describe(first.geometry()), "second": describe(second.geometry()), "export": export})
}

fn numbered_margin_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let opened = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-numbered-margin-story.docx"
        ))
        .unwrap();
    let g = opened.geometry();
    let pages: Vec<_> = (0..g.rows.len())
        .map(|page| {
            [StoryKind::Header, StoryKind::Footer].map(|kind| g.page_story(page, kind).unwrap())
        })
        .collect();
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 7,
                offset: 0,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({"snapshot": physical_result(g), "pages": pages, "export": export})
}

fn numbered_table_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let case = table_revision(
        &mut session,
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-numbered-table-cells-separate.docx"
        ),
    );
    let rejection = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-numbered-table-cells-shared.docx"
        ))
        .err()
        .unwrap();
    json!({"case": case, "rejection": rejection})
}

fn table_fixture(font: Vec<u8>, font_size: i32, input: &[u8]) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    table_revision(&mut session, input)
}

fn table_revision(session: &mut LayoutSession, input: &[u8]) -> Value {
    let source = session.open_sized_section_pages(input).unwrap();
    let geometry = source.geometry();
    let pages: Vec<_> = (0..geometry.rows.len())
        .map(|page| geometry.page_table_rows(page).unwrap())
        .collect();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = source
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({"snapshot": physical_result(geometry), "pages": pages, "export": export})
}

fn table_look_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let control = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-table-look-control.docx"
        ))
        .unwrap();
    let mut painter = rocx_render::PagePainter::default();
    let svg: Vec<_> = (0..control.geometry().rows.len())
        .map(|page| {
            painter
                .paint_page_svg(&session, control.geometry(), page)
                .unwrap()
        })
        .collect();
    let inert = table_revision(
        &mut session,
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-table-look-inert.docx"),
    );
    let diagnostic = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-table-look-conditional.docx"
        ))
        .err()
        .expect("a conditional default table style must reject");
    json!({"inert": inert, "svg": svg, "diagnostic": diagnostic})
}

fn table_margins_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    macro_rules! input {
        ($variant:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-table-margins-",
                $variant,
                ".docx"
            ))
            .as_slice()
        };
    }
    json!(
        [input!("direct"), input!("inherited"), input!("override")]
            .map(|docx| table_revision(&mut session, docx))
    )
}

fn default_row_split_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    macro_rules! input {
        ($variant:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-default-row-split-",
                $variant,
                ".docx"
            ))
            .as_slice()
        };
    }
    let accepted = [
        input!("split-direct"),
        input!("implicit-direct"),
        input!("implicit"),
        input!("inert-look"),
    ]
    .map(|docx| table_revision(&mut session, docx));
    let rejected = [input!("mixed-implicit"), input!("conditional")]
        .map(|docx| session.open_sized_section_pages(docx).err().unwrap());
    json!({"accepted": accepted, "rejected": rejected})
}

fn keep_next_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let input =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-keep-next.docx");
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let source = session.open_sized_pages(input).unwrap();
    let export = source
        .preview_replace(
            TextPoint {
                paragraph: 3,
                offset: 0,
            },
            TextPoint {
                paragraph: 3,
                offset: 4,
            },
            "Alpha Delta Alpha Delta",
        )
        .unwrap();
    let oversized = session.open_sized_pages(&export).unwrap();
    let shortened = session.open_sized_pages(input).unwrap();
    let warm = session.open_sized_pages(input).unwrap();
    json!({
        "initial": physical_result(source.geometry()),
        "oversized": physical_result(oversized.geometry()),
        "shortened": physical_result(shortened.geometry()),
        "warm": physical_result(warm.geometry()),
        "export": export,
    })
}

fn decimal_list_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let input =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-decimal-lists.docx");
    let mut session = LayoutSession::new(font, font_size).unwrap();
    list_fixture(&mut session, input)
}

fn writer_corpus(font: Vec<u8>, font_size: i32) -> Value {
    const SINGLE: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-single-column.docx"
    );
    const COLUMNS: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-two-columns.docx"
    );
    const ALTERNATE: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf");
    let mut sized = LayoutSession::new(font.clone(), font_size).unwrap();
    let mut named = LayoutSession::with_direct_fonts(
        "DejaVu Sans".into(),
        font,
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        font_size,
    )
    .unwrap();
    json!([SINGLE, COLUMNS].map(|input| {
        json!({
            "sized": sized.open_sized_section_pages(input).err().unwrap(),
            "named": named.open_direct_font_section_pages(input).err().unwrap(),
        })
    }))
}

fn writer_inherited_fonts(font: Vec<u8>, font_size: i32) -> Value {
    const CONTROL: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-inherited-fonts-latin-only.docx"
    );
    const INPUT: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-inherited-fonts.docx"
    );
    const LOGICAL_START: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-inherited-fonts-logical-start.docx"
    );
    const INLINE_BREAK: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/application-corpus/writer-inherited-fonts-inline-break.docx"
    );
    const ALTERNATE: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf");
    let mut session = LayoutSession::with_direct_fonts(
        "DejaVu Sans".into(),
        font,
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        font_size,
    )
    .unwrap();
    let control = session.open_direct_font_section_pages(CONTROL).unwrap();
    let opened = session.open_direct_font_section_pages(INPUT).unwrap();
    let logical_start = session
        .open_direct_font_section_pages(LOGICAL_START)
        .unwrap();
    let inline_break = session
        .open_direct_font_section_pages(INLINE_BREAK)
        .unwrap();
    let successor = inline_break
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 1,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let geometry = opened.geometry();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let diagnostics = ["中", "क", "א", "é"].map(|text| {
        let preview = opened
            .preview_insert(caret.page, caret.x, caret.top, text)
            .unwrap();
        session
            .open_direct_font_section_pages(&preview)
            .err()
            .unwrap()
    });
    json!({
        "control": physical_result(control.geometry()),
        "snapshot": physical_result(geometry),
        "logicalStart": physical_result(logical_start.geometry()),
        "inlineBreak": physical_result(inline_break.geometry()),
        "inlineBreakExport": inline_break.preview_insert(successor.page, successor.x, successor.top, "!").unwrap(),
        "diagnostics": diagnostics,
        "export": opened.preview_insert(caret.page, caret.x, caret.top, "!").unwrap(),
        "logicalStartExport": logical_start.preview_insert(caret.page, caret.x, caret.top, "!").unwrap(),
    })
}

fn direct_font_fixture(primary: Vec<u8>, font_size: i32, inherited: bool) -> Value {
    const ALTERNATE: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf");
    const FIRST: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-direct-faces.docx");
    const SECOND: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-direct-faces-alt.docx");
    const INHERITED: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-inherited-faces.docx");
    const INHERITED_UPDATED: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-inherited-faces-alt.docx"
    );
    let (docs, paragraphs, edit) = if inherited {
        ([INHERITED, INHERITED_UPDATED], 4, 1)
    } else {
        ([FIRST, SECOND], 3, 2)
    };
    let mut session = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        primary,
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        font_size,
    )
    .unwrap();
    json!(docs.map(|input| {
        let opened = session.open_direct_font_pages(input).unwrap();
        let geometry = opened.geometry();
        let face_slots: Vec<_> = (0..paragraphs)
            .map(|paragraph| geometry.paragraph_font_slot(paragraph))
            .collect();
        let caret = geometry
            .caret_box(
                TextPoint {
                    paragraph: edit,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let export = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        json!({ "snapshot": physical_result(geometry), "slots": face_slots, "export": export })
    }))
}

fn sectioned_font_fixture(primary: Vec<u8>, font_size: i32) -> Value {
    const ALTERNATE: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf");
    const FIRST: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-sectioned-faces.docx");
    const SECOND: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-sectioned-faces-alt.docx"
    );
    let mut session = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        primary,
        "Layout Alternate".into(),
        ALTERNATE.to_vec(),
        font_size,
    )
    .unwrap();
    json!([FIRST, SECOND].map(|input| {
        let opened = session.open_direct_font_section_pages(input).unwrap();
        let geometry = opened.geometry();
        let slots: Vec<_> = (0..5).map(|p| geometry.paragraph_font_slot(p)).collect();
        let metrics: Vec<_> = (0..geometry.rows.len())
            .map(|page| {
                let metrics = geometry.page_metrics(page).unwrap();
                json!({"section": metrics.section, "spec": page_spec(metrics.spec)})
            })
            .collect();
        let caret = geometry
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        json!({
            "snapshot": physical_result(geometry),
            "slots": slots,
            "metrics": metrics,
            "export": opened.preview_insert(caret.page, caret.x, caret.top, "!").unwrap(),
        })
    }))
}

fn trailing_page_break_fixture(font: Vec<u8>, font_size: i32) -> Value {
    const FLAT: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-trailing-page-break-flat.docx"
    );
    const SPLIT: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-trailing-page-break.docx"
    );
    const START: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-trailing-page-break-start.docx"
    );
    plain_section_revisions(font, font_size, [FLAT, SPLIT, FLAT, START], false)
}

fn justification_fixture(font: Vec<u8>, font_size: i32) -> Value {
    const LEFT: &[u8] = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-justification-left.docx"
    );
    const BOTH: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-justification.docx");
    plain_section_revisions(font, font_size, [LEFT, BOTH, LEFT], true)
}

fn plain_section_revisions<const N: usize>(
    font: Vec<u8>,
    font_size: i32,
    inputs: [&[u8]; N],
    paint: bool,
) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let mut painter = rocx_render::PagePainter::default();
    let revisions = inputs.map(|docx| {
        let opened = session.open_sized_section_pages(docx).unwrap();
        let geometry = opened.geometry();
        let caret = geometry
            .caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let export = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let mut result = json!({ "snapshot": physical_result(geometry), "export": export });
        if paint {
            result["svg"] = json!(painter.paint_page_svg(&session, geometry, 0).unwrap());
        }
        result
    });
    json!(revisions.as_slice())
}

fn roman_list_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let upper =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-roman-lists.docx");
    let lower = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-roman-lists-lower.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    json!([
        list_fixture(&mut session, upper),
        list_fixture(&mut session, lower)
    ])
}

fn letter_list_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let upper =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-letter-lists.docx");
    let lower = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-letter-lists-lower.docx"
    );
    let mut session = LayoutSession::new(font, font_size).unwrap();
    json!([
        list_fixture(&mut session, upper),
        list_fixture(&mut session, lower)
    ])
}

fn bullet_list_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let decimal =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-decimal-lists.docx");
    let bullet =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-bullet-lists.docx");
    let mut session = LayoutSession::new(font, font_size).unwrap();
    json!([
        list_fixture(&mut session, decimal),
        list_fixture(&mut session, bullet)
    ])
}

fn list_fixture(session: &mut LayoutSession, input: &[u8]) -> Value {
    list_fixture_at(session, input, 3)
}

fn list_fixture_at(session: &mut LayoutSession, input: &[u8], paragraph: usize) -> Value {
    let source = session.open_sized_section_pages(input).unwrap();
    let geometry = source.geometry();
    let labels: Vec<_> = (0..geometry.rows.len())
        .map(|page| geometry.page_list_labels(page).unwrap())
        .collect();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = source
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({"snapshot": physical_result(geometry), "labels": labels, "export": export})
}

fn story_fixture(font: Vec<u8>, font_size: i32, input: &[u8]) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let source = session.open_sized_section_pages(input).unwrap();
    story_result(
        &session,
        &source,
        TextPoint {
            paragraph: 7,
            offset: 0,
        },
    )
}

fn story_link_fixtures(font: Vec<u8>, font_size: i32) -> Value {
    macro_rules! inputs {
        ($kind:literal, $case:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-",
                $kind,
                "-links-",
                $case,
                ".docx"
            ))
            .as_slice()
        };
    }
    let probe = |cases: [&[u8]; 2], bad: &[u8]| {
        let cases = cases.map(|input| story_fixture(font.clone(), font_size, input));
        let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
        let rejected = session.open_sized_section_pages(bad).err().unwrap();
        json!({ "cases": cases, "rejected": rejected })
    };
    json!({
        "header": probe([inputs!("header", "local"), inputs!("header", "inherited")], inputs!("header", "non-http")),
        "footer": probe([inputs!("footer", "local"), inputs!("footer", "inherited")], inputs!("footer", "non-http"))
    })
}

fn variant_link_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let source = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-variant-story-links-linked.docx"
        ))
        .unwrap();
    let caret = source
        .geometry()
        .caret_box(
            TextPoint {
                paragraph: 5,
                offset: 5,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = source
        .preview_insert(caret.page, caret.x, caret.top, &" Alpha".repeat(24))
        .unwrap();
    let edited = session.open_sized_section_pages(&export).unwrap();
    let bad = session
        .open_sized_section_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-variant-story-links-non-http.docx"
        ))
        .err()
        .unwrap();
    json!({
        "initial": story_pages(&session, source.geometry()),
        "reflow": story_pages(&session, edited.geometry()),
        "export": export,
        "rejected": bad,
    })
}

fn named_story_fixture(font: Vec<u8>, font_size: i32, input: &[u8], edit: usize) -> Value {
    let mut session = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        font,
        "Layout Alternate".into(),
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf").to_vec(),
        font_size,
    )
    .unwrap();
    let source = session.open_direct_font_section_pages(input).unwrap();
    story_result(
        &session,
        &source,
        TextPoint {
            paragraph: edit,
            offset: 2,
        },
    )
}

fn named_language_fixture(font_size: i32) -> [Value; 4] {
    let control = include_bytes!(
        "../../../crates/rocx-layout/tests/fixtures/physical-named-language-control.docx"
    );
    let mut session = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        include_bytes!("../../../crates/rocx-layout/tests/fonts/EnglishWitness.ttf").to_vec(),
        "Layout Alternate".into(),
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf").to_vec(),
        font_size,
    )
    .unwrap();
    [
        control.as_slice(),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-language-defaults.docx"
        ),
        include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-named-language-style.docx"
        ),
        control,
    ]
    .map(|input| {
        let opened = session.open_direct_font_section_pages(input).unwrap();
        story_result(
            &session,
            &opened,
            TextPoint {
                paragraph: 0,
                offset: 2,
            },
        )
    })
}

fn named_theme_fixture(font_size: i32) -> Value {
    macro_rules! theme {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../crates/rocx-layout/tests/fixtures/physical-named-theme-",
                $name,
                ".docx"
            ))
            .as_slice()
        };
    }
    let mut session = LayoutSession::with_direct_fonts(
        "Layout English Witness".into(),
        include_bytes!("../../../crates/rocx-layout/tests/fonts/EnglishWitness.ttf").to_vec(),
        "Layout Alternate".into(),
        include_bytes!("../../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf").to_vec(),
        font_size,
    )
    .unwrap();
    let opened = [
        theme!("literal"),
        theme!("defaults"),
        theme!("style"),
        theme!("defaults"),
    ]
    .map(|input| {
        let source = session.open_direct_font_section_pages(input).unwrap();
        story_result(
            &session,
            &source,
            TextPoint {
                paragraph: 0,
                offset: 2,
            },
        )
    });
    let rejected = [
        ("missing", theme!("missing")),
        ("unsupported", theme!("unsupported")),
        ("dormant-script", theme!("dormant-script")),
    ]
    .map(|(variant, input)| {
        (
            variant,
            session.open_direct_font_section_pages(input).err().unwrap(),
        )
    });
    json!({ "opened": opened, "rejected": rejected })
}

fn story_result(session: &LayoutSession, source: &SectionedPages, edit: TextPoint) -> Value {
    let geometry = source.geometry();
    let pages = story_pages(session, geometry);
    let caret = geometry.caret_box(edit, Affinity::Downstream).unwrap();
    let export = source
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    json!({"snapshot": physical_result(geometry), "pages": pages, "export": export})
}

fn story_pages(session: &LayoutSession, geometry: &PhysicalSnapshot) -> Vec<Value> {
    let mut painter = rocx_render::PagePainter::default();
    (0..geometry.rows.len())
        .map(|page| {
            json!({
                "section": geometry.page_metrics(page).unwrap().section,
                "header": geometry.page_story(page, StoryKind::Header),
                "footer": geometry.page_story(page, StoryKind::Footer),
                "svg": painter.paint_page_svg(session, geometry, page).unwrap(),
            })
        })
        .collect()
}

fn next_page_fixture(font: Vec<u8>, font_size: i32, input: &[u8]) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let opened = session.open_sized_section_pages(input).unwrap();
    let geometry = opened.geometry();
    let metrics: Vec<_> = (0..geometry.rows.len())
        .map(|page| {
            let metrics = geometry.page_metrics(page).unwrap();
            json!({"section": metrics.section, "spec": page_spec(metrics.spec)})
        })
        .collect();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 3,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let labels = (0..geometry.rows.len())
        .map(|page| geometry.page_number_label(page))
        .collect::<Vec<_>>();
    json!({"snapshot": physical_result(geometry), "metrics": metrics, "labels": labels, "export": export})
}

fn line_numbering_fixtures(font: &[u8], size: i32) -> Vec<Value> {
    macro_rules! fixture {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!(
                    "../../../crates/rocx-layout/tests/fixtures/physical-line-numbering-",
                    $name,
                    ".docx",
                ))
                .as_slice(),
            )
        };
    }
    [
        fixture!("control"),
        fixture!("newPage-0"),
        fixture!("newPage-17"),
        fixture!("newSection-0"),
        fixture!("newSection-17"),
        fixture!("continuous-0"),
        fixture!("continuous-17"),
    ]
    .into_iter()
    .map(|(name, input)| {
        let mut session = LayoutSession::new(font.to_vec(), size).unwrap();
        let opened = session.open_sized_section_pages(input).unwrap();
        let geometry = opened.geometry();
        let mut painter = rocx_render::PagePainter::default();
        let labels: Vec<_> = (0..geometry.rows.len())
            .map(|page| geometry.page_line_numbers(page).unwrap())
            .collect();
        let svg: Vec<_> = (0..geometry.rows.len())
            .map(|page| painter.paint_page_svg(&session, geometry, page).unwrap())
            .collect();
        let start = TextPoint {
            paragraph: 2,
            offset: 0,
        };
        let end = TextPoint {
            paragraph: 2,
            offset: 2,
        };
        let caret = geometry.caret_box(end, Affinity::Downstream).unwrap();
        let export = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let unsupported = (name != "control").then(|| {
            ["".into(), "A3 ".repeat(80)].map(|text: String| {
                let preview = opened.preview_replace(start, end, &text).unwrap();
                let message = session.open_sized_section_pages(&preview).err().unwrap();
                json!([text, message])
            })
        });
        json!({"name": name, "snapshot": physical_result(geometry), "labels": labels,
            "svg": svg, "export": export, "unsupported": unsupported})
    })
    .collect()
}

fn equal_columns_fixture(font: Vec<u8>, font_size: i32, input: &[u8]) -> Value {
    let mut session = LayoutSession::new(font.clone(), font_size).unwrap();
    let opened = session.open_sized_section_pages(input).unwrap();
    let geometry = opened.geometry();
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 0,
                offset: 1,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let export = opened
        .preview_insert(caret.page, caret.x, caret.top, " A A")
        .unwrap();
    let warm = session.open_sized_section_pages(&export).unwrap();
    let fresh = LayoutSession::new(font, font_size)
        .unwrap()
        .open_sized_section_pages(&export)
        .unwrap();
    assert_eq!(warm.geometry().rows, fresh.geometry().rows);
    let rules = |snapshot: &PhysicalSnapshot| {
        (0..snapshot.rows.len())
            .map(|page| snapshot.page_column_separator(page))
            .collect::<Vec<_>>()
    };
    assert_eq!(rules(warm.geometry()), rules(fresh.geometry()));
    json!({
        "snapshot": physical_result(geometry),
        "edited": physical_result(warm.geometry()),
        "initialRules": rules(geometry),
        "editedRules": rules(warm.geometry()),
        "export": export,
    })
}

fn sized_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let input =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-font-sizes.docx");
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let opened = session.open_sized_pages(input).unwrap();
    let mut draft = session.open_sized_working_pages(input, 2).unwrap();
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
    draft
        .apply(&mut session, &caret, &caret, " well")
        .unwrap()
        .unwrap();
    json!({
        "snapshot": physical_result(opened.geometry()),
        "edited": physical_result(draft.geometry()),
        "sourceParagraphs": draft.source_paragraphs(draft.geometry()).unwrap(),
        "export": draft.export_docx(draft.geometry()).unwrap(),
    })
}

fn vertical_fixture(session: &mut LayoutSession) -> Value {
    let input = ["hello", "a", "hello"].map(String::from);
    let spec = PageSpec {
        width: 5000,
        height: 5000,
        left: 100,
        right: 100,
        top: 100,
        bottom: 100,
        space_before: 0,
        space_after: 0,
    };
    let snapshot = session.layout_pages(&input, spec).unwrap();
    let row = &snapshot.rows[0][0];
    let x = row.x + snapshot.layout.paragraphs[0][0].width;
    let navigation = navigation_path(
        &snapshot,
        0,
        x,
        row.top,
        &[
            ("down", CaretMove::Down),
            ("down", CaretMove::Down),
            ("up", CaretMove::Up),
            ("up", CaretMove::Up),
            ("lineStart", CaretMove::LineStart),
            ("right", CaretMove::Right),
            ("lineEnd", CaretMove::LineEnd),
            ("up", CaretMove::Up),
        ],
    );
    json!({"input": input, "spec": page_spec(spec), "path": navigation})
}

fn navigation_path(
    snapshot: &PhysicalSnapshot,
    page: usize,
    x: i32,
    y: i32,
    directions: &[(&str, CaretMove)],
) -> Value {
    let mut position = snapshot.hit_position(page, x, y);
    let initial = position.as_ref().map(position_json);
    let moves: Vec<_> = directions
        .iter()
        .map(|&(spelling, direction)| {
            position = position
                .as_ref()
                .and_then(|current| snapshot.move_caret(current, direction));
            json!([spelling, position.as_ref().map(position_json)])
        })
        .collect();
    json!({"at": [page, x, y], "initial": initial, "moves": moves})
}

fn position_json(position: &VisualPosition) -> Value {
    let affinity = match position.affinity {
        Affinity::Upstream => "upstream",
        Affinity::Downstream => "downstream",
    };
    let mut result = json!({"point": position.point, "affinity": affinity});
    if let Some(x) = position.preferred_x {
        result["preferredX"] = json!(x);
    }
    result
}

fn opened_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let mut session = LayoutSession::new(font, font_size).unwrap();
    let opened = session
        .open_pages(include_bytes!(
            "../../../crates/rocx-layout/tests/fixtures/physical-plain.docx"
        ))
        .expect("open physical plain fixture");
    let geometry = opened.geometry();
    let text_point = |paragraph, offset| TextPoint { paragraph, offset };
    let insert_at = geometry
        .caret_box(text_point(3, 3), Affinity::Upstream)
        .unwrap();
    let hard_break = geometry
        .caret_box(text_point(2, 4), Affinity::Upstream)
        .unwrap();
    let (anchor, focus) = (text_point(3, 2), text_point(3, 1)); // Reverse selection of 😀.
    let insert_text = " hello 😀";
    let replace_text = "o";
    let insert = opened
        .preview_insert(insert_at.page, insert_at.x, insert_at.top, insert_text)
        .expect("native insert preview");
    let replace = opened
        .preview_replace(anchor, focus, replace_text)
        .expect("native replace preview");
    let delete = opened
        .preview_replace(anchor, focus, "")
        .expect("native deletion preview");
    for (bytes, expected) in [
        (&insert, "a😀a hello 😀"),
        (&replace, "aoa"),
        (&delete, "aa"),
    ] {
        let (actual, _) =
            rocx_layout::plain_section(&ImportedDocument::open(bytes).unwrap()).unwrap();
        assert_eq!(actual[3], expected);
    }
    let refused = opened
        .preview_insert(hard_break.page, hard_break.x, hard_break.top, "!")
        .expect_err("hard break must not become an editable text paragraph");
    let refused_replace = opened
        .preview_replace(text_point(2, 4), text_point(2, 5), "!")
        .expect_err("hard break must not accept range edits");
    json!({
        "spec": page_spec(opened.spec()),
        "snapshot": physical_result(geometry),
        "insert": {"at": insert_at, "text": insert_text, "bytes": insert},
        "replace": {"anchor": anchor, "focus": focus, "text": replace_text, "bytes": replace},
        "delete": delete,
        "refused": {"at": hard_break, "insertError": refused, "replaceError": refused_replace},
    })
}

fn working_fixture(font: Vec<u8>, font_size: i32) -> Value {
    let docx = include_bytes!("../../../crates/rocx-layout/tests/fixtures/working-text.docx");
    let mut session = LayoutSession::with_cache_budget(font.clone(), font_size, 0).unwrap();
    let mut working = session.open_working_pages(docx, 0).unwrap();
    let spec = page_spec(working.spec());
    let initial = physical_result(working.geometry());
    let source_paragraphs = working
        .source_paragraphs(working.geometry())
        .unwrap()
        .to_vec();
    let point = |offset| TextPoint {
        paragraph: 0,
        offset,
    };
    let mut steps = Vec::new();
    let mut trace_export = None;
    for (anchor, focus, text) in [
        (4, 4, " small words"),
        (3, 1, "o\u{301}"),
        (16, 17, ""),
        (0, 16, ""),
        (0, 0, "😀e\u{301}"),
    ] {
        let at = |offset| {
            working
                .geometry()
                .caret_box(point(offset), Affinity::Upstream)
                .unwrap()
        };
        let (anchor, focus) = (at(anchor), at(focus));
        let hit = |at: rocx_layout::CaretBox| {
            working
                .geometry()
                .hit_position(at.page, at.x, at.top)
                .unwrap()
        };
        let (start, end) = (hit(anchor), hit(focus));
        let caret = working
            .apply(&mut session, &start, &end, text)
            .unwrap()
            .unwrap();
        let state = json!({
            "anchor": anchor, "focus": focus, "text": text,
            "caret": position_json(&caret), "snapshot": physical_result(working.geometry()),
            "sourceParagraphs": working.source_paragraphs(working.geometry()).unwrap(),
        });
        steps.push(state);
        if steps.len() == 3 {
            let mut cold = LayoutSession::new(font.clone(), font_size).unwrap();
            let source = cold.open_pages(docx).unwrap();
            let expected = source
                .preview_replace(point(1), point(5), "o\u{301}😀 small words")
                .expect("direct original-snapshot edit");
            assert_eq!(working.export_docx(working.geometry()).unwrap(), expected);
            let reopened = cold.open_pages(&expected).unwrap();
            assert_eq!(working.geometry().rows, reopened.geometry().rows);
            assert_eq!(
                working.geometry().layout.paragraphs,
                reopened.geometry().layout.paragraphs
            );
            trace_export = Some(expected);
        }
    }
    let before_cancel = working.geometry().clone();
    working.cancel(&mut session, &before_cancel).unwrap();
    json!({
        "spec": spec, "initial": initial, "steps": steps,
        "sourceParagraphs": source_paragraphs,
        "traceExport": trace_export.unwrap(), "cancelled": physical_result(working.geometry()),
    })
}

fn physical_revisions(
    font: Vec<u8>,
    font_size: i32,
    width: i32,
    paragraphs: &[String],
    edit: &[String],
) -> Vec<Value> {
    let mut exact = PageSpec {
        width: width + 291,
        height: 20_000,
        left: 121,
        right: 170,
        top: 153,
        bottom: 220,
        space_before: 17,
        space_after: 29,
    };
    let mut probe = LayoutSession::new(font.clone(), font_size).unwrap();
    let roomy = probe.layout_pages(paragraphs, exact).unwrap();
    exact.height = roomy.rows[0][1].bottom + exact.bottom;
    let tight = PageSpec {
        bottom: exact.bottom + 1,
        ..exact
    };
    let mut session = LayoutSession::new(font, font_size).unwrap();
    [
        (paragraphs, exact),
        (paragraphs, exact),
        (paragraphs, tight),
        (paragraphs, tight),
        (edit, tight),
    ]
    .map(|(input, spec)| {
        let snapshot = session.layout_pages(input, spec).expect("physical layout");
        let row = &snapshot.rows[0][0];
        let width = snapshot.layout.paragraphs[row.paragraph][row.line].width;
        let navigation = navigation_path(
            &snapshot,
            0,
            row.x + width,
            row.top,
            &[("right", CaretMove::Right), ("left", CaretMove::Left)],
        );
        json!({
            "input": input, "spec": page_spec(spec), "snapshot": physical_result(&snapshot),
            "navigation": navigation,
        })
    })
    .into()
}

fn page_spec(spec: PageSpec) -> Value {
    json!({
        "width": spec.width, "height": spec.height, "left": spec.left, "right": spec.right,
        "top": spec.top, "bottom": spec.bottom, "spaceBefore": spec.space_before,
        "spaceAfter": spec.space_after,
    })
}

fn physical_result(snapshot: &PhysicalSnapshot) -> Value {
    let hits: Vec<_> = snapshot
        .rows
        .iter()
        .enumerate()
        .flat_map(|(page, rows)| {
            rows.iter().flat_map(move |row| {
                let width = snapshot.layout.paragraphs[row.paragraph][row.line].width;
                [
                    (row.x - 1, row.baseline),
                    (row.x, row.top - 1),
                    (row.x, row.top),
                    (row.x + width / 2, row.baseline),
                    (row.x + width, row.bottom - 1),
                    (row.x + width + 1, row.baseline),
                    (row.x, row.bottom),
                ]
                .map(|(x, y)| json!([page, x, y, snapshot.hit_test(page, x, y)]))
            })
        })
        .collect();
    let mut points = Vec::new();
    for (paragraph, lines) in snapshot.layout.paragraphs.iter().enumerate() {
        for line in lines.iter() {
            points.extend(line.carets.iter().map(|caret| TextPoint {
                paragraph,
                offset: caret.offset,
            }));
        }
    }
    let first = points[0];
    let last = *points.last().unwrap();
    let invalid = TextPoint {
        paragraph: snapshot.layout.paragraphs.len(),
        offset: 0,
    };
    points.push(invalid);
    let carets: Vec<_> = points
        .into_iter()
        .flat_map(|point| {
            [
                ("upstream", Affinity::Upstream),
                ("downstream", Affinity::Downstream),
            ]
            .map(|(name, affinity)| {
                json!([point_json(point), name, snapshot.caret_box(point, affinity)])
            })
        })
        .collect();
    let selections = [
        (first, last),
        (last, first),
        (first, first),
        (first, invalid),
    ]
    .map(|(anchor, focus)| {
        json!([
            point_json(anchor),
            point_json(focus),
            snapshot.selection_rects(anchor, focus)
        ])
    });
    json!({
        "layout": snapshot.layout, "rows": snapshot.rows, "hits": hits,
        "carets": carets, "selections": selections,
    })
}

fn point_json(point: TextPoint) -> Value {
    json!({"paragraph": point.paragraph, "offset": point.offset})
}
