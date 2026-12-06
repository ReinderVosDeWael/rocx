//! Typed views of the original package. Rust owns parsing and anchor validation.
mod view;

use crate::{
    boundary::{self as b, Failure, Operation, Paths, Record},
    host::Wire,
    program::{Hooks, read_limits},
};
use rocx::{
    Result,
    editor::{ImportedDocument, ImportedHeader, ImportedInlineNode, ImportedStory, InlineAnchor},
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::JsValue;

pub(crate) const HOOKS: Hooks = Hooks {
    operations: &[
        ("openDocx", (open, Paths::Package)),
        ("importedBody", (body, Paths::Package)),
        (
            "importedBodyRangeMarkers",
            (body_range_markers, Paths::Package),
        ),
        ("importedControls", (controls, Paths::Package)),
        ("importedStoryControls", (story_controls, Paths::Package)),
        ("importedControlSites", (control_sites, Paths::Package)),
        ("importedSections", (sections, Paths::Package)),
        ("importedInlineAt", (inline_at, Paths::Package)),
        ("importedChartSeries", (chart_series, Paths::Package)),
        ("importedDefaultHeaders", (default_headers, Paths::Package)),
        ("importedStories", (stories, Paths::Package)),
        ("importedEntryStories", (entry_stories, Paths::Package)),
        ("importedPartTables", (part_tables, Paths::Package)),
        ("importedStyles", (styles, Paths::Package)),
        ("importedStyleAnchor", (style_anchor, Paths::Package)),
        ("importedCoreTitle", (core_title, Paths::Package)),
        ("importedCoreSubject", (core_subject, Paths::Package)),
        ("importedMetadataField", (metadata_field, Paths::Package)),
        ("importedCustomProperty", (custom_property, Paths::Package)),
        (
            "importedDocumentDefaults",
            (document_defaults, Paths::Package),
        ),
        (
            "importedDefaultAlignment",
            (default_alignment, Paths::Package),
        ),
        ("importedAbstractStarts", (abstract_starts, Paths::Package)),
        (
            "importedNumberingCatalog",
            (numbering_catalog, Paths::Package),
        ),
        (
            "importedCellParagraphAnchor",
            (cell_paragraph_anchor, Paths::Package),
        ),
        (
            "importedStoryParagraphAnchor",
            (story_paragraph_anchor, Paths::Package),
        ),
        (
            "importedStoryParagraphNumbering",
            (story_paragraph_numbering, Paths::Package),
        ),
        (
            "importedNumberingInstances",
            (numbering_instances, Paths::Package),
        ),
        (
            "importedParagraphNumbering",
            (paragraph_numbering, Paths::Package),
        ),
        (
            "importedStoryInlineStructure",
            (story_inline_structure, Paths::Package),
        ),
    ],
    ..Hooks::EMPTY
};

const DOCUMENT_METHODS: &[(&str, &str)] = &[
    ("body", "importedBody"),
    ("bodyRangeMarkers", "importedBodyRangeMarkers"),
    ("controls", "importedControls"),
    ("storyControls", "importedStoryControls"),
    ("controlSites", "importedControlSites"),
    ("previewWrapControl", "importedPreviewWrapControl"),
    ("previewReplaceControl", "importedPreviewReplaceControl"),
    ("previewUnwrapControl", "importedPreviewUnwrapControl"),
    ("previewControlChoice", "importedPreviewControlChoice"),
    ("sections", "importedSections"),
    ("inlineAt", "importedInlineAt"),
    ("chartSeries", "importedChartSeries"),
    ("defaultHeaders", "importedDefaultHeaders"),
    ("stories", "importedStories"),
    ("entryStories", "importedEntryStories"),
    ("partTables", "importedPartTables"),
    ("editPartTables", "importedEditPartTables"),
    ("styles", "importedStyles"),
    ("styleAnchor", "importedStyleAnchor"),
    ("coreTitle", "importedCoreTitle"),
    ("coreSubject", "importedCoreSubject"),
    ("documentDefaults", "importedDocumentDefaults"),
    ("metadataField", "importedMetadataField"),
    ("customProperty", "importedCustomProperty"),
    ("defaultAlignment", "importedDefaultAlignment"),
    ("abstractStarts", "importedAbstractStarts"),
    ("numberingInstances", "importedNumberingInstances"),
    ("numberingCatalog", "importedNumberingCatalog"),
    ("paragraphNumbering", "importedParagraphNumbering"),
    ("cellParagraphAnchor", "importedCellParagraphAnchor"),
    ("storyParagraphAnchor", "importedStoryParagraphAnchor"),
    ("storyParagraphNumbering", "importedStoryParagraphNumbering"),
    // Editor operations borrow the same ImportedSource and original Rust anchors.
    ("editStoryText", "importedEditStoryText"),
    ("editStoryReference", "importedEditStoryReference"),
    ("editStoryBlocks", "importedEditStoryBlocks"),
    ("editEntryInlines", "importedEditEntryInlines"),
    ("replaceField", "importedReplaceField"),
    ("fieldAt", "importedFieldAt"),
    ("patchField", "importedPatchField"),
    ("setPairedRange", "importedSetPairedRange"),
    ("editRunFormat", "importedEditRunFormat"),
    ("editNoteReference", "importedEditNoteReference"),
    ("editEntry", "importedEditEntry"),
    ("previewTrackedText", "importedPreviewTrackedText"),
    ("previewTrackedBold", "importedPreviewTrackedBold"),
    ("previewTrackedParagraph", "importedPreviewTrackedParagraph"),
    (
        "previewParagraphRevision",
        "importedPreviewParagraphRevision",
    ),
    ("previewTrackedMove", "importedPreviewTrackedMove"),
    ("previewRevision", "importedPreviewRevision"),
    ("preview", "importedPreview"),
    ("previewLayout", "importedPreviewLayout"),
    ("guardedFormatting", "importedGuardedFormatting"),
    (
        "previewGuardedFormatting",
        "importedPreviewGuardedFormatting",
    ),
    ("previewHeaderImage", "importedPreviewHeaderImage"),
];

#[derive(Default)]
struct Anchors {
    sections: RefCell<HashMap<usize, JsValue>>,
    styles: RefCell<HashMap<String, JsValue>>,
    controls: RefCell<HashMap<usize, JsValue>>,
    story_controls: RefCell<HashMap<usize, JsValue>>,
    control_sites: RefCell<HashMap<usize, JsValue>>,
    paragraphs: RefCell<HashMap<usize, JsValue>>,
    tables: RefCell<HashMap<usize, JsValue>>,
    physical_tables: RefCell<HashMap<(String, Vec<usize>), JsValue>>,
    headers: RefCell<HashMap<(usize, rocx::editor::SectionStoryKind, usize), JsValue>>,
    inlines: RefCell<HashMap<InlineKey, JsValue>>,
}

#[derive(Eq, Hash, PartialEq)]
enum InlineKey {
    Body(*const ImportedInlineNode),
    Story(StoryPosition),
}

// Rust's default-header and full story inspections have separate allocations
// for the same physical part. The part and source indices identify both copies.
#[derive(Clone, Eq, Hash, PartialEq)]
struct StoryPosition {
    part: Rc<str>,
    block: usize,
    path: Vec<usize>,
}

struct InlineSource {
    anchor: InlineAnchor,
    story: Option<StoryPosition>,
}

pub(crate) fn inline_anchor(value: &Wire, path: &str) -> Result<InlineAnchor> {
    Ok(b::borrow::<InlineSource>(value, path)?.anchor.clone())
}

fn entry_stories(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    view::try_array(
        source
            .document()
            .entry_stories()?
            .iter()
            .map(|entry| view::entry(entry, &source.anchors)),
    )
}

fn part_tables(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let source = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let args = b::list(&call.get("args")?, "args")?;
    let owner = args
        .first()
        .filter(|v| !v.js().is_undefined())
        .map(|v| b::string(v, "ownerPart"))
        .transpose()?;
    Ok(view::array(
        source
            .document()
            .part_tables(owner.as_deref())?
            .into_iter()
            .map(|t| {
                let v = b::record(&[
                    ("partName", t.part_name.as_str().into()),
                    ("depth", (t.depth as u32).into()),
                    (
                        "path",
                        view::array(t.path.iter().map(|i| (*i as u32).into())),
                    ),
                    (
                        "anchor",
                        view::cached(
                            &source.anchors.physical_tables,
                            (t.part_name.clone(), t.path.clone()),
                            "tableAnchor",
                            &t.anchor,
                        ),
                    ),
                    (
                        "gridWidths",
                        view::array(
                            t.grid_widths
                                .iter()
                                .map(|w| w.map_or(JsValue::NULL, JsValue::from)),
                        ),
                    ),
                    ("properties", view::table_properties(&t.properties)),
                    (
                        "rowProperties",
                        view::array(t.row_properties.iter().map(view::table_properties)),
                    ),
                    (
                        "cellProperties",
                        view::array(
                            t.cell_properties
                                .iter()
                                .map(|row| view::array(row.iter().map(view::table_properties))),
                        ),
                    ),
                ]);
                if let Some(id) = t.entry_id {
                    b::set(&v, "entryId", &id.into())
                }
                v
            }),
    ))
}

fn control_sites(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(view::array(
        source
            .document
            .control_sites()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                b::record(&[
                    (
                        "anchor",
                        view::cached(&source.anchors.control_sites, i, "controlSite", s),
                    ),
                    ("context", s.context.as_str().into()),
                    ("text", s.text.as_str().into()),
                ])
            }),
    ))
}

fn controls(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(control_views(
        source.document.controls(),
        &source.anchors.controls,
    ))
}
fn story_controls(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(control_views(
        &source.document.story_controls()?,
        &source.anchors.story_controls,
    ))
}
fn control_views(
    controls: &[rocx::editor::ImportedControl],
    cache: &RefCell<HashMap<usize, JsValue>>,
) -> JsValue {
    view::array(controls.iter().enumerate().map(|(i, c)| {
        let value = b::record(&[
            ("anchor", view::cached(cache, i, "controlAnchor", &c.anchor)),
            ("context", c.context.as_str().into()),
            ("bound", c.bound.into()),
            ("kind", c.kind.into()),
            (
                "choices",
                view::array(c.choices.iter().map(|i| {
                    b::record(&[
                        ("displayText", i.display_text.as_str().into()),
                        ("value", i.value.as_str().into()),
                    ])
                })),
            ),
        ]);
        for (key, v) in [
            ("ownerPart", &c.owner_part),
            ("entryId", &c.entry_id),
            ("id", &c.id),
            ("selected", &c.selected),
            ("multiLine", &c.multi_line),
            ("tag", &c.tag),
            ("alias", &c.alias),
            ("lock", &c.lock),
        ] {
            if let Some(v) = v {
                b::set(&value, key, &v.as_str().into());
            }
        }
        if let Some(i) = c.entry_index {
            b::set(&value, "entryIndex", &(i as f64).into());
        }
        value
    }))
}

fn styles(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(source
        .document()
        .styles()?
        .map_or(JsValue::UNDEFINED, |styles| {
            let items = styles.styles.iter().map(|style| {
                let value = b::record(&[("kind", style.kind.as_str().into())]);
                for (key, item) in [
                    ("id", style.id.as_deref()),
                    ("name", style.name.as_deref()),
                    ("basedOn", style.based_on.as_deref()),
                    ("nextStyle", style.next_style.as_deref()),
                    ("linkedStyle", style.linked_style.as_deref()),
                    (
                        "kindXml",
                        match &style.kind {
                            rocx::editor::StyleKind::Unsupported(raw) => Some(raw.as_str()),
                            rocx::editor::StyleKind::Missing => None,
                            kind => Some(kind.as_str()),
                        },
                    ),
                ] {
                    if let Some(item) = item {
                        b::set(&value, key, &item.into());
                    }
                }
                b::set(
                    &value,
                    "propertyXml",
                    &view::array(style.property_xml.iter().map(|s| s.as_str().into())),
                );
                value
            });
            b::record(&[
                ("partName", styles.part_name.as_str().into()),
                ("styles", view::array(items)),
            ])
        }))
}

fn style_anchor(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let source = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let id = b::string(&argument(&call, "id")?, "id")?;
    let target = source.document().style_anchor(&id)?;
    Ok(view::cached(
        &source.anchors.styles,
        id,
        "styleAnchor",
        &target,
    ))
}

fn body_range_markers(input: &Wire) -> Result<JsValue> {
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(view::array(
        doc.document().body_range_markers()?.into_iter().map(|m| {
            let value = b::record(&[
                ("bodyIndex", (m.body_index as u32).into()),
                ("inlineIndex", (m.inline_index as u32).into()),
                ("kind", m.kind.into()),
            ]);
            if let Some(s) = m.id {
                b::set(&value, "id", &s.into());
            }
            if let Some(s) = m.name {
                b::set(&value, "name", &s.into());
            }
            value
        }),
    ))
}
fn core_title(input: &Wire) -> Result<JsValue> {
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(doc
        .document()
        .core_title()?
        .map_or(JsValue::UNDEFINED, Into::into))
}
fn core_subject(input: &Wire) -> Result<JsValue> {
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(doc
        .document()
        .core_subject()?
        .map_or(JsValue::UNDEFINED, Into::into))
}
fn metadata_field(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let field = b::string(&argument(&call, "field")?, "field")?.parse()?;
    Ok(doc
        .document()
        .metadata_field(field)?
        .map_or(JsValue::UNDEFINED, Into::into))
}
fn custom_property(input: &Wire) -> Result<JsValue> {
    use rocx::editor::CustomValue;
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let name = b::string(&argument(&call, "name")?, "name")?;
    Ok(match doc.document().custom_property(&name)? {
        Some(CustomValue::Boolean(v)) => v.into(),
        Some(CustomValue::Text(v)) => v.into(),
        None => JsValue::UNDEFINED,
    })
}
fn default_alignment(input: &Wire) -> Result<JsValue> {
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(doc
        .document()
        .default_alignment()?
        .as_ref()
        .map_or(JsValue::UNDEFINED, crate::text_layout::alignment_view))
}
fn document_defaults(input: &Wire) -> Result<JsValue> {
    use rocx::editor::DefaultValue as V;
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    let record = b::record(&[]);
    for (field, v) in doc.document().document_defaults()? {
        b::set(
            &record,
            field.key(),
            &match v {
                V::Bool(b) => b.into(),
                V::Integer(i) => (i as f64).into(),
                V::Text(s) => s.into(),
                V::Tabs(tabs) => view::array(tabs.into_iter().map(|t| {
                    let tab = b::record(&[
                        ("positionTwips", t.position_twips.into()),
                        ("alignment", t.alignment.into()),
                    ]);
                    if let Some(s) = t.leader {
                        b::set(&tab, "leader", &s.into());
                    }
                    tab
                })),
            },
        );
    }
    Ok(record)
}
fn abstract_starts(input: &Wire) -> Result<JsValue> {
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(view::array(
        doc.document().abstract_starts()?.into_iter().map(|s| {
            let record = b::record(&[
                ("abstractId", s.abstract_id.into()),
                ("level", s.level.into()),
            ]);
            if let Some(v) = s.start {
                b::set(&record, "start", &v.into());
            }
            record
        }),
    ))
}

fn numbering_instances(input: &Wire) -> Result<JsValue> {
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(view::array(
        doc.document().numbering_instances()?.into_iter().map(|n| {
            b::record(&[
                ("numId", n.num_id.into()),
                (
                    "replacementLevels",
                    view::array(n.replacement_levels.into_iter().map(Into::into)),
                ),
                ("abstractId", n.abstract_id.into()),
                (
                    "startOverrides",
                    view::array(n.start_overrides.into_iter().map(|s| {
                        b::record(&[("level", s.level.into()), ("start", s.start.into())])
                    })),
                ),
            ])
        }),
    ))
}

fn numbering_catalog(input: &Wire) -> Result<JsValue> {
    use crate::styles::{imported_numbering_level as level, start_override_view};
    let doc = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    let catalog = doc.document().numbering_catalog()?;
    let abstracts = view::array(catalog.abstracts.iter().map(|a| {
        let record = b::record(&[
            ("abstractId", a.abstract_id.into()),
            ("levels", view::array(a.levels.iter().map(level))),
        ]);
        if let Some(value) = &a.style_link {
            b::set(&record, "styleLink", &value.as_str().into());
        }
        if let Some(value) = &a.num_style_link {
            b::set(&record, "numStyleLink", &value.as_str().into());
        }
        record
    }));
    let instances = view::array(catalog.instances.iter().map(|n| {
        b::record(&[
            ("numId", n.num_id.into()),
            ("abstractId", n.abstract_id.into()),
            (
                "styleIds",
                view::array(n.style_ids.iter().map(|s| s.as_str().into())),
            ),
            (
                "startOverrides",
                view::array(n.start_overrides.iter().map(start_override_view)),
            ),
            (
                "levelOverrides",
                view::array(n.level_overrides.iter().map(level)),
            ),
        ])
    }));
    Ok(b::record(&[
        ("abstracts", abstracts),
        ("instances", instances),
    ]))
}

fn paragraph_numbering(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let p =
        b::borrow::<rocx::editor::ParagraphAnchor>(&argument(&call, "paragraph")?, "paragraph")?;
    Ok(doc
        .document()
        .paragraph_numbering(&p)?
        .map_or(JsValue::UNDEFINED, |r| {
            b::record(&[("id", r.id.into()), ("level", r.level.into())])
        }))
}

fn story_paragraph_anchor(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let args = argument(&call, "site")?;
    let site = Record::new(&args, "site", &["ownerPart", "entryId", "blockIndex"])?;
    let owner = b::string(&site.get("ownerPart")?, "site.ownerPart")?;
    let id = site.get("entryId")?;
    let entry = if id.js().is_undefined() {
        None
    } else {
        Some(b::string(&id, "site.entryId")?)
    };
    let index = b::u64_number(&site.get("blockIndex")?, "site.blockIndex")?
        .try_into()
        .map_err(|_| Failure::invalid("site.blockIndex", "invalid index"))?;
    Ok(b::handle(
        "storyParagraphAnchor",
        doc.document()
            .story_paragraph_anchor(&owner, index, entry.as_deref())?,
        JsValue::UNDEFINED,
    ))
}

fn cell_paragraph_anchor(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let args = argument(&call, "site")?;
    let site = Record::new(
        &args,
        "site",
        &["target", "rowIndex", "cellIndex", "blockIndex"],
    )?;
    let target = b::borrow::<rocx::editor::TableAnchor>(&site.get("target")?, "site.target")?;
    let index = |k| {
        b::u64_number(&site.get(k)?, &site.path(k))?
            .try_into()
            .map_err(|_| Failure::invalid(&site.path(k), "invalid index"))
    };
    Ok(b::handle(
        "storyParagraphAnchor",
        doc.document().cell_paragraph_anchor(
            &target,
            index("rowIndex")?,
            index("cellIndex")?,
            index("blockIndex")?,
        )?,
        JsValue::UNDEFINED,
    ))
}
fn story_paragraph_numbering(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let target = b::borrow::<rocx::editor::StoryParagraphAnchor>(
        &argument(&call, "paragraph")?,
        "paragraph",
    )?;
    Ok(doc
        .document()
        .story_paragraph_numbering(&target)?
        .map_or(JsValue::UNDEFINED, |r| {
            b::record(&[("id", r.id.into()), ("level", r.level.into())])
        }))
}

pub(crate) struct ImportedSource {
    document: ImportedDocument,
    anchors: Rc<Anchors>,
}

impl ImportedSource {
    /// Borrow the unmodified Rust snapshot for preview and package operations.
    pub(crate) fn document(&self) -> &ImportedDocument {
        &self.document
    }
}

struct StorySource {
    slot: StorySlot,
    part: Rc<str>,
    anchors: Rc<Anchors>,
}

enum StorySlot {
    DefaultHeader(ImportedHeader),
    Story(ImportedStory),
}

impl StorySource {
    fn handle(slot: StorySlot, anchors: &Rc<Anchors>) -> Result<JsValue> {
        let (kind, part, view) = match &slot {
            StorySlot::DefaultHeader(header) => (
                "importedHeader",
                header.part_name.as_str(),
                view::header(header, anchors)?,
            ),
            StorySlot::Story(story) => (
                "importedStory",
                story.part_name.as_str(),
                view::story(story, anchors)?,
            ),
        };
        let part = Rc::from(part);
        Ok(b::handle_with_methods(
            kind,
            Self {
                slot,
                part,
                anchors: anchors.clone(),
            },
            view,
            &[("inlineStructure", "importedStoryInlineStructure")],
        ))
    }
}

fn open(input: &Wire) -> Result<JsValue> {
    let input = Record::new(input, "", &["bytes", "options"])?;
    let options = input.get("options")?;
    let limits = if options.js().is_undefined() {
        Default::default()
    } else {
        let options = Record::new(&options, "options", &["readLimits"])?;
        read_limits(&options.get("readLimits")?, "options.readLimits")?
    };
    let bytes = b::bytes(&input.get("bytes")?, &Operation::new().pass(), "bytes")?;
    let document = ImportedDocument::open_with_limits(&bytes, limits)?;
    Ok(b::handle_with_methods(
        "importedDocument",
        ImportedSource {
            document,
            anchors: Rc::default(),
        },
        JsValue::UNDEFINED,
        DOCUMENT_METHODS,
    ))
}

fn call(input: &Wire) -> Result<Record> {
    Record::new(input, "", &["target", "args"])
}

fn argument(call: &Record, path: &str) -> Result<Wire> {
    b::list(&call.get("args")?, "args")?
        .into_iter()
        .next()
        .ok_or_else(|| Failure::invalid(path, "missing argument"))
}

fn body(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    view::try_array(
        source
            .document()
            .body()
            .iter()
            .enumerate()
            .map(|(i, block)| view::body_block(block, i, &source.anchors)),
    )
}

fn sections(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    Ok(view::array(
        source
            .document()
            .sections()?
            .iter()
            .enumerate()
            .map(|(i, s)| view::section(s, i, &source.anchors)),
    ))
}

fn inline_at(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let source = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let target = b::borrow::<InlineSource>(&argument(&call, "anchor")?, "anchor")?;
    let node = source.document().inline_at(&target.anchor)?;
    view::inline_node(node, &source.anchors, target.story.as_ref())
}

fn chart_series(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let doc = b::borrow::<ImportedSource>(&call.get("target")?, "document")?;
    let target = b::borrow::<InlineSource>(&argument(&call, "anchor")?, "anchor")?;
    let (labels, values) = doc.document().chart_series(&target.anchor)?;
    Ok(b::record(&[
        (
            "categories",
            view::array(labels.into_iter().map(JsValue::from)),
        ),
        ("values", view::array(values.into_iter().map(JsValue::from))),
    ]))
}

fn default_headers(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    view::try_array(
        source
            .document()
            .default_headers()?
            .into_iter()
            .map(|header| StorySource::handle(StorySlot::DefaultHeader(header), &source.anchors)),
    )
}

fn stories(input: &Wire) -> Result<JsValue> {
    let source = b::borrow::<ImportedSource>(&call(input)?.get("target")?, "document")?;
    view::try_array(
        source
            .document()
            .stories()?
            .into_iter()
            .map(|story| StorySource::handle(StorySlot::Story(story), &source.anchors)),
    )
}

fn story_inline_structure(input: &Wire) -> Result<JsValue> {
    let call = call(input)?;
    let source = b::borrow::<StorySource>(&call.get("target")?, "story")?;
    let index = b::u64_number(&argument(&call, "blockIndex")?, "blockIndex")?;
    let Ok(block) = usize::try_from(index) else {
        return Ok(JsValue::UNDEFINED);
    };
    let nodes = match &source.slot {
        StorySlot::DefaultHeader(header) => header.inline_structure(block),
        StorySlot::Story(story) => story.inline_structure(block),
    };
    nodes.map_or(Ok(JsValue::UNDEFINED), |nodes| {
        view::inline_nodes(
            nodes,
            &source.anchors,
            Some(&StoryPosition {
                part: source.part.clone(),
                block,
                path: Vec::new(),
            }),
        )
    })
}
