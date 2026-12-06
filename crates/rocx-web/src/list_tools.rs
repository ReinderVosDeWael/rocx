//! Svelte list and paragraph-layout commands over snapshot-bound core targets.

use crate::{
    Result,
    formatting::{self, integer, measurement, token, unsupported},
    json::{Object, fields},
};
use rocx::{
    NumberingAlignment, NumberingLevel, NumberingReference, ParagraphFormat,
    editor::{
        BodyBlock, EditBatch, ImportedConcreteNumbering, ImportedDocument,
        ImportedNumberingCatalog, ImportedNumberingLevel, ImportedParagraph, LayoutField as Field,
        LayoutTab, LayoutValue as Layout, NumberingEdit, ResourceEdit,
    },
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const INDENTS: [(&str, Field); 3] = [
    ("leftPt", Field::LeftIndent),
    ("rightPt", Field::RightIndent),
    ("firstLinePt", Field::FirstLineIndent),
];
const ALIGN: [&str; 4] = ["left", "center", "right", "both"];
const TABS: [&str; 4] = ["left", "center", "right", "decimal"];
const LEADERS: [&str; 6] = ["none", "dot", "hyphen", "underscore", "heavy", "middleDot"];

pub(crate) struct Lists<'a> {
    doc: &'a ImportedDocument,
    catalog: Option<ImportedNumberingCatalog>,
}

#[derive(Default)]
struct Resolved<'a> {
    instance: Option<&'a ImportedConcreteNumbering>,
    levels: BTreeMap<u8, &'a ImportedNumberingLevel>,
    style: Option<&'a str>,
}

impl Resolved<'_> {
    fn can_restart(&self) -> bool {
        self.style == Some("decimal")
            && self
                .instance
                .is_some_and(|instance| instance.level_overrides.is_empty())
    }
}

impl<'a> Lists<'a> {
    pub(crate) fn read(doc: &'a ImportedDocument) -> Self {
        Self {
            doc,
            catalog: doc.numbering_catalog().ok(),
        }
    }

    pub(crate) fn catalog(&self) -> Value {
        json!({"canStartList": self.catalog.is_some()})
    }

    fn reference(&self, paragraph: &ImportedParagraph) -> rocx::Result<Option<NumberingReference>> {
        self.doc.paragraph_numbering(&paragraph.anchor)
    }

    fn resolve(&self, reference: Option<&NumberingReference>) -> Resolved<'_> {
        let result = || {
            let catalog = self.catalog.as_ref()?;
            let reference = reference?;
            let instance = catalog
                .instances
                .iter()
                .find(|item| item.num_id == reference.id)?;
            let definition = catalog
                .abstracts
                .iter()
                .find(|item| item.abstract_id == instance.abstract_id)?;
            if definition.style_link.is_some() || definition.num_style_link.is_some() {
                return None;
            }
            let levels: BTreeMap<_, _> = definition
                .levels
                .iter()
                .filter_map(|base| {
                    let level = instance
                        .level_overrides
                        .iter()
                        .find(|level| level.level == base.level)
                        .unwrap_or(base);
                    (!level.has_opaque_content).then_some((base.level, level))
                })
                .collect();
            let style = levels
                .get(&reference.level)
                .and_then(|level| level.format.as_deref());
            Some(Resolved {
                instance: Some(instance),
                levels,
                style,
            })
        };
        result().unwrap_or_default()
    }

    fn previous(&self, slot: usize) -> Option<(NumberingReference, &str)> {
        let BodyBlock::Paragraph(paragraph) = self.doc.body().get(slot.checked_sub(1)?)? else {
            return None;
        };
        let reference = self.reference(paragraph).ok()??;
        let style = self
            .resolve(Some(&reference))
            .style
            .filter(|s| matches!(*s, "decimal" | "bullet"))?;
        Some((reference, style))
    }

    pub(crate) fn row(&self, paragraph: &ImportedParagraph, slot: usize) -> Value {
        let reference = self.reference(paragraph);
        let current = reference.as_ref().ok().and_then(Option::as_ref);
        let resolved = self.resolve(current);
        let previous = self.previous(slot);
        let continue_style = previous
            .as_ref()
            .filter(|(previous, _)| reference.is_ok() && current != Some(previous))
            .map(|(_, style)| *style);
        let levels = if resolved.style.is_some() {
            resolved
                .levels
                .keys()
                .map(|level| level + 1)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let active = current.filter(|r| r.id != 0);
        json!({
            "alignment": token(paragraph, Field::Alignment),
            "indents": {
                "leftPt": integer(paragraph, Field::LeftIndent, 20.),
                "rightPt": integer(paragraph, Field::RightIndent, 20.),
                "firstLinePt": integer(paragraph, Field::FirstLineIndent, 20.),
            },
            "tabs": direct_tabs(paragraph).iter().map(|tab| {
                let mut value = json!({"positionPt": f64::from(tab.position) / 20., "alignment": tab.alignment});
                if let Some(leader) = &tab.leader { value["leader"] = json!(leader); }
                value
            }).collect::<Vec<_>>(),
            "list": {
                "readable": reference.is_ok(),
                "hasDirectList": active.is_some(),
                "style": resolved.style,
                "level": active.map(|r| r.level + 1),
                "levels": levels,
                "canRestart": resolved.can_restart(),
                "continueStyle": continue_style,
            }
        })
    }

    pub(crate) fn apply(
        &self,
        paragraph: &ImportedParagraph,
        slot: usize,
        options: &Value,
    ) -> Result<Option<Vec<u8>>> {
        if paragraph.has_opaque_content || paragraph.mark_revision.is_some() {
            return Err(unsupported());
        }
        let options = options.as_object().ok_or_else(unsupported)?;
        let command = options
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(unsupported)?;
        let keys: &[&str] = match command {
            "alignment" => &["command", "alignment"],
            "indents" => &["command", "indents"],
            "setTab" => &["command", "positionPt", "alignment", "leader"],
            "removeTab" => &["command", "positionPt"],
            "startList" => &["command", "style"],
            "listLevel" => &["command", "level"],
            "continueList" | "removeList" | "restartList" => &["command"],
            _ => return Err(unsupported()),
        };
        fields(options, keys, &[]).map_err(|_| unsupported())?;
        if let Some(layout) = layout_edits(paragraph, command, options)? {
            return formatting::apply_layout(self.doc, paragraph, &layout);
        }
        let resources = self
            .numbering(paragraph, slot, command, options)?
            .into_iter()
            .map(ResourceEdit::Numbering)
            .collect::<Vec<_>>();
        self.doc
            .preview_edits(EditBatch {
                resources: &resources,
                ..Default::default()
            })
            .and_then(|preview| preview.to_docx())
            .map(Some)
            .map_err(|_| unsupported())
    }

    fn numbering(
        &self,
        paragraph: &ImportedParagraph,
        slot: usize,
        command: &str,
        options: &Object,
    ) -> Result<Vec<NumberingEdit>> {
        let current = self.reference(paragraph).map_err(|_| unsupported())?;
        let target = |value| NumberingEdit::Paragraph {
            target: paragraph.anchor.clone(),
            value,
        };
        if command == "removeList" {
            return if current.as_ref().is_some_and(|r| r.id != 0) {
                Ok(vec![target(None)])
            } else {
                Err(unsupported())
            };
        }
        let catalog = self.catalog.as_ref().ok_or_else(unsupported)?;
        let mut edits = Vec::new();
        let reference = match command {
            "startList" => {
                let style = options["style"]
                    .as_str()
                    .filter(|s| matches!(*s, "bullet" | "decimal"))
                    .ok_or_else(unsupported)?;
                let num_id = available(catalog.instances.iter().map(|i| i.num_id));
                let abstract_id = available(catalog.abstracts.iter().map(|i| i.abstract_id));
                edits.push(NumberingEdit::AddAbstract {
                    abstract_id,
                    levels: new_levels(style),
                });
                edits.push(NumberingEdit::AddInstance {
                    num_id,
                    abstract_id,
                });
                NumberingReference {
                    id: num_id,
                    level: 0,
                }
            }
            "continueList" => {
                let (reference, _) = self.previous(slot).ok_or_else(unsupported)?;
                if current.as_ref() == Some(&reference) {
                    return Err(unsupported());
                }
                reference
            }
            "listLevel" => {
                let resolved = self.resolve(current.as_ref());
                let level = options["level"]
                    .as_u64()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|level| resolved.style.is_some() && resolved.levels.contains_key(level))
                    .ok_or_else(unsupported)?;
                NumberingReference {
                    id: current.ok_or_else(unsupported)?.id,
                    level,
                }
            }
            "restartList" => {
                let resolved = self.resolve(current.as_ref());
                let instance = resolved
                    .instance
                    .filter(|_| resolved.can_restart())
                    .ok_or_else(unsupported)?;
                let level = current.ok_or_else(unsupported)?.level;
                let num_id = available(catalog.instances.iter().map(|i| i.num_id));
                edits.push(NumberingEdit::AddInstance {
                    num_id,
                    abstract_id: instance.abstract_id,
                });
                edits.extend(
                    instance
                        .start_overrides
                        .iter()
                        .filter(|item| item.level != level)
                        .map(|item| NumberingEdit::InstanceStart {
                            num_id,
                            level: item.level,
                            start: Some(item.start),
                        }),
                );
                edits.push(NumberingEdit::InstanceStart {
                    num_id,
                    level,
                    start: Some(1),
                });
                NumberingReference { id: num_id, level }
            }
            _ => return Err(unsupported()),
        };
        edits.push(target(Some(reference)));
        Ok(edits)
    }
}

type LayoutEdits = Vec<(Field, Option<Layout>)>;

fn layout_edits(
    paragraph: &ImportedParagraph,
    command: &str,
    options: &Object,
) -> Result<Option<LayoutEdits>> {
    let token = |value: &Value, admitted: &[&str]| {
        value
            .as_str()
            .filter(|s| admitted.contains(s))
            .map(str::to_owned)
            .ok_or_else(unsupported)
    };
    let measure =
        |value: &Value| measurement(value, -f64::from(i32::MAX) / 20.).ok_or_else(unsupported);
    let edits = match command {
        "alignment" => {
            let value = &options["alignment"];
            let alignment = if value.is_null() {
                None
            } else {
                Some(Layout::Token(token(value, &ALIGN)?))
            };
            vec![(Field::Alignment, alignment)]
        }
        "indents" => {
            let indents = options["indents"]
                .as_object()
                .filter(|fields| !fields.is_empty())
                .ok_or_else(unsupported)?;
            indents
                .iter()
                .map(|(name, value)| {
                    let field = INDENTS
                        .iter()
                        .find_map(|(key, field)| (*key == name).then_some(*field))
                        .ok_or_else(unsupported)?;
                    Ok((
                        field,
                        if value.is_null() {
                            None
                        } else {
                            Some(Layout::Integer(measure(value)?))
                        },
                    ))
                })
                .collect::<Result<_>>()?
        }
        "setTab" | "removeTab" => {
            let position = measure(&options["positionPt"])?;
            let mut tabs = direct_tabs(paragraph).to_vec();
            let index = tabs.iter().position(|tab| tab.position == position);
            if command == "removeTab" {
                tabs.remove(index.ok_or_else(unsupported)?);
            } else {
                let alignment = token(&options["alignment"], &TABS)?;
                let leader = token(&options["leader"], &LEADERS)?;
                let tab = LayoutTab {
                    position,
                    alignment,
                    leader: (leader != "none").then_some(leader),
                };
                if let Some(index) = index {
                    tabs[index] = tab;
                } else {
                    tabs.insert(
                        tabs.iter()
                            .position(|tab| tab.position > position)
                            .unwrap_or(tabs.len()),
                        tab,
                    );
                }
            }
            vec![(
                Field::TabStops,
                (!tabs.is_empty()).then_some(Layout::Tabs(tabs)),
            )]
        }
        _ => return Ok(None),
    };
    Ok(Some(edits))
}

fn direct_tabs(paragraph: &ImportedParagraph) -> &[LayoutTab] {
    match paragraph.layout.get(&Field::TabStops) {
        Some(Layout::Tabs(tabs)) => tabs,
        _ => &[],
    }
}

fn available(ids: impl Iterator<Item = u32>) -> u32 {
    let used = ids.collect::<BTreeSet<_>>();
    (1000..)
        .find(|id| !used.contains(id))
        .expect("bounded catalog always has a free ID")
}

fn new_levels(style: &str) -> Vec<NumberingLevel> {
    (0u8..9)
        .map(|level| NumberingLevel {
            level,
            start: 1,
            format: style.into(),
            text: if style == "bullet" {
                ["•", "◦", "▪"][usize::from(level % 3)].into()
            } else {
                format!("%{}.", level + 1)
            },
            alignment: Some(NumberingAlignment::Left),
            paragraph_format: Some(
                ParagraphFormat::default()
                    .with_left_indent(36. + 18. * f64::from(level))
                    .with_first_line_indent(-18.),
            ),
            ..Default::default()
        })
        .collect()
}
