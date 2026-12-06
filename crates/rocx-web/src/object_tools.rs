//! Physical body slots for existing table, picture and link operations.

use crate::{Result, formatting::unsupported, json::fields, session::invalid_single_line};
use rocx::{
    RunFormat, TableLayout,
    editor::{
        BodyBlock, EditBatch, EditPreview, ImportedCellBlock, ImportedDocument, ImportedInline,
        ImportedInlineNode, ImportedRowChild, ImportedTable, ImportedTableCell, ImportedTableChild,
        InlineAction, InlineAnchor, InlineEdit, TableAnchor, TableOperation, TableStructureEdit,
    },
};
use serde_json::{Value, json};

const APPEND_ROW: &str = "appendTableRow";
const APPEND_COLUMN: &str = "appendTableColumn";
const REMOVE_ROW: &str = "removeEmptyTableRow";
const REMOVE_COLUMN: &str = "removeEmptyTableColumn";
const LAYOUT: &str = "setTableLayout";
const ALT: &str = "setImageAltText";
const TOOLTIP: &str = "setLinkTooltip";
pub(crate) const PROBE_LIMIT: usize = 48;

enum Object<'a> {
    Table(
        &'a TableAnchor,
        usize,
        usize,
        Option<TableLayout>,
        bool,
        bool,
    ),
    Image(usize, &'a InlineAnchor, Option<&'a str>),
    Link(usize, &'a InlineAnchor, Option<&'a str>),
}

enum Operation {
    Table(TableStructureEdit),
    Inline(Box<InlineEdit>),
}

impl Operation {
    fn preview(&self, doc: &ImportedDocument) -> rocx::Result<EditPreview> {
        let batch = match self {
            Self::Table(edit) => EditBatch {
                structural: std::slice::from_ref(edit),
                ..Default::default()
            },
            Self::Inline(edit) => EditBatch {
                inline_edits: std::slice::from_ref(edit.as_ref()),
                ..Default::default()
            },
        };
        doc.preview_edits(batch)
    }
}

impl Object<'_> {
    fn index(&self) -> Option<usize> {
        match self {
            Self::Table(..) => None,
            Self::Image(index, ..) | Self::Link(index, ..) => Some(*index),
        }
    }

    fn commands(&self) -> Vec<(&'static str, Operation)> {
        let table = |anchor: &TableAnchor, operation| {
            Operation::Table(TableStructureEdit {
                target: anchor.clone(),
                operation,
            })
        };
        match self {
            Self::Table(anchor, rows, columns, layout, remove_row, remove_column) => {
                let mut commands = vec![
                    (APPEND_ROW, table(anchor, TableOperation::InsertRow(*rows))),
                    (
                        APPEND_COLUMN,
                        table(anchor, TableOperation::InsertColumn(*columns)),
                    ),
                    (
                        LAYOUT,
                        table(
                            anchor,
                            TableOperation::Layout(Some(if *layout == Some(TableLayout::Fixed) {
                                TableLayout::Autofit
                            } else {
                                TableLayout::Fixed
                            })),
                        ),
                    ),
                ];
                if *remove_row {
                    commands.push((
                        REMOVE_ROW,
                        table(anchor, TableOperation::RemoveRow(*rows - 1)),
                    ));
                }
                if *remove_column {
                    commands.push((
                        REMOVE_COLUMN,
                        table(anchor, TableOperation::RemoveColumn(*columns - 1)),
                    ));
                }
                commands
            }
            Self::Image(_, anchor, alt) => vec![(
                ALT,
                inline(
                    anchor,
                    InlineAction::SetDrawingDescription(alt.map(str::to_owned)),
                ),
            )],
            Self::Link(_, anchor, tip) => vec![(
                TOOLTIP,
                inline(
                    anchor,
                    InlineAction::HyperlinkTooltip(tip.map(str::to_owned)),
                ),
            )],
        }
    }

    fn model(&self, commands: Vec<&str>) -> Value {
        match self {
            Self::Table(_, rows, cols, layout, ..) => json!({
                "kind":"table", "rows": rows, "columns": cols, "layout": layout.map(layout_name), "commands": commands,
            }),
            Self::Image(index, _, alt) => {
                json!({"kind":"image", "target": index, "altText": alt, "commands": commands})
            }
            Self::Link(index, _, tip) => {
                json!({"kind":"link", "target": index, "tooltip": tip, "commands": commands})
            }
        }
    }
}

fn inline(anchor: &InlineAnchor, action: InlineAction) -> Operation {
    Operation::Inline(Box::new(InlineEdit {
        target: anchor.clone(),
        action,
    }))
}

fn layout_name(layout: TableLayout) -> &'static str {
    match layout {
        TableLayout::Fixed => "fixed",
        TableLayout::Autofit => "autofit",
    }
}

fn empty(cell: &ImportedTableCell) -> bool {
    matches!(cell.grid_span, None | Some(1)) && cell.vertical_merge.is_none()
        && matches!(cell.blocks.as_slice(), [ImportedCellBlock::Paragraph(_)])
        && cell.inline_structure(0).is_some_and(|nodes| nodes.iter().all(|node| {
            matches!(node, ImportedInlineNode::Run(run)
                if run.drawing.is_none() && run.property_revision.is_none() && !run.has_opaque_formatting
                    && run.format == RunFormat::default() && run.hidden.is_none()
                    && run.items.iter().all(|item| matches!(item, ImportedInline::Text(text) if text.is_empty())))
        }))
}

fn table_object(table: &ImportedTable) -> Option<Object<'_>> {
    let cols = table.grid_widths.len();
    let rows = table.children.len();
    if rows == 0 || cols == 0 {
        return None;
    }
    let mut last_col = cols > 1;
    let mut last_row = false;
    for (index, row) in table.children.iter().enumerate() {
        let ImportedTableChild::Row(row) = row else {
            return None;
        };
        if row.children.len() != cols {
            return None;
        }
        let mut row_empty = true;
        for (index, cell) in row.children.iter().enumerate() {
            let ImportedRowChild::Cell(cell) = cell else {
                return None;
            };
            let empty = empty(cell);
            row_empty &= empty;
            if index == cols - 1 {
                last_col &= empty;
            }
        }
        if index == rows - 1 {
            last_row = row_empty && rows > 1;
        }
    }
    Some(Object::Table(
        &table.anchor,
        rows,
        cols,
        table.layout,
        last_row,
        last_col,
    ))
}

fn objects(block: &BodyBlock) -> Box<dyn Iterator<Item = Object<'_>> + '_> {
    match block {
        BodyBlock::Table(table) => Box::new(table_object(table).into_iter()),
        BodyBlock::Paragraph(paragraph) if paragraph.mark_revision.is_none() => {
            Box::new(
                paragraph.inline_structure.iter().enumerate().filter_map(
                    |(index, node)| match node {
                        ImportedInlineNode::Run(run) if run.property_revision.is_none() => {
                            let picture = run.drawing.as_ref()?;
                            (picture.kind == "image"
                                && picture.placement == "inline"
                                && picture.relationship_id.is_some())
                            .then_some(Object::Image(
                                index,
                                &run.anchor,
                                picture.description.as_deref(),
                            ))
                        }
                        ImportedInlineNode::Hyperlink(link) => {
                            Some(Object::Link(index, &link.anchor, link.tooltip.as_deref()))
                        }
                        _ => None,
                    },
                ),
            )
        }
        _ => Box::new(std::iter::empty()),
    }
}

pub(crate) fn row(doc: &ImportedDocument, block: &BodyBlock, budget: &mut usize) -> Option<Value> {
    let mut metadata = Vec::new();
    if *budget == 0 {
        return None;
    }
    for object in objects(block) {
        let mut supported = Vec::new();
        for (command, operation) in object.commands() {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            if operation.preview(doc).is_ok() {
                supported.push(command);
            }
        }
        if !supported.is_empty() {
            metadata.push(object.model(supported));
        }
        if *budget == 0 {
            break;
        }
    }
    (!metadata.is_empty()).then(|| json!(metadata))
}

pub(crate) fn apply(
    doc: &ImportedDocument,
    slot: usize,
    start: usize,
    end: usize,
    value: &Value,
) -> Result<Option<Vec<u8>>> {
    if start != 0 || end != 0 {
        return Err(unsupported());
    }
    let options = value.as_object().ok_or_else(unsupported)?;
    let command = options
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(unsupported)?;
    let (index, layout, text) = match command {
        APPEND_ROW | APPEND_COLUMN | REMOVE_ROW | REMOVE_COLUMN => {
            fields(options, &["command"], &[]).map_err(|_| unsupported())?;
            (None, None, None)
        }
        LAYOUT => {
            fields(options, &["command", "layout"], &[]).map_err(|_| unsupported())?;
            let layout = match options["layout"].as_str() {
                Some("fixed") => TableLayout::Fixed,
                Some("autofit") => TableLayout::Autofit,
                _ => return Err(unsupported()),
            };
            (None, Some(layout), None)
        }
        ALT | TOOLTIP => {
            fields(options, &["command", "target", "text"], &[]).map_err(|_| unsupported())?;
            let target = options["target"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(unsupported)?;
            let text = options["text"]
                .as_str()
                .filter(|text| {
                    text.chars().count() <= 250
                        && !invalid_single_line(text)
                        && !text.contains(|c| matches!(c, '\u{7f}'..='\u{9f}'))
                })
                .ok_or_else(unsupported)?;
            (Some(target), None, (!text.is_empty()).then_some(text))
        }
        _ => return Err(unsupported()),
    };
    let block = doc.body().get(slot).ok_or_else(unsupported)?;
    for object in objects(block).filter(|object| object.index() == index) {
        let Some((_, operation)) = object
            .commands()
            .into_iter()
            .find(|(operation, _)| *operation == command)
        else {
            continue;
        };
        let (operation, unchanged) = match (&object, command) {
            (Object::Table(anchor, _, _, current, ..), LAYOUT) => {
                let op = TableOperation::Layout(layout);
                (
                    Operation::Table(TableStructureEdit {
                        target: (*anchor).clone(),
                        operation: op,
                    }),
                    *current == layout,
                )
            }
            (Object::Image(_, anchor, old), ALT) => (
                inline(
                    anchor,
                    InlineAction::SetDrawingDescription(text.map(str::to_owned)),
                ),
                *old == text,
            ),
            (Object::Link(_, anchor, old), TOOLTIP) => (
                inline(
                    anchor,
                    InlineAction::HyperlinkTooltip(text.map(str::to_owned)),
                ),
                *old == text,
            ),
            _ => (operation, false),
        };
        let preview = operation.preview(doc).map_err(|_| unsupported())?;
        return if unchanged {
            Ok(None)
        } else {
            preview.to_docx().map(Some).map_err(|_| unsupported())
        };
    }
    Err(unsupported())
}
