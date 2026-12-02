//! Guarded paragraph spacing for ordinary sectioned body flow.

use super::{Children, attrs, content};
use crate::xml::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedLineSpacing {
    /// Units of 1/240 of the natural single-line advance.
    Auto(i32),
    /// Minimum line box height in twips.
    Minimum(i32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResolvedParagraphSpacing {
    pub before_twips: Option<i32>,
    pub after_twips: Option<i32>,
    pub line: Option<ResolvedLineSpacing>,
}

impl ResolvedParagraphSpacing {
    pub(super) fn read(node: &Node, direct: bool) -> Result<Self, String> {
        attrs(node, &["w:before", "w:after", "w:line", "w:lineRule"])?;
        content(node, Children::Empty)?;
        let measure = |attr, min| {
            node.get(attr)
                .map(|value| {
                    value
                        .parse::<i32>()
                        .ok()
                        .filter(|&n| n >= min)
                        .ok_or_else(|| format!("expected w:spacing attribute {attr} >= {min}"))
                })
                .transpose()
        };
        let line = match (node.get("w:line"), node.get("w:lineRule")) {
            (None, None) => None,
            (Some(_), Some("auto")) => measure("w:line", 240)?.map(ResolvedLineSpacing::Auto),
            (Some(_), Some("atLeast")) if direct => {
                measure("w:line", 1)?.map(ResolvedLineSpacing::Minimum)
            }
            _ => return Err("expected w:spacing line and an explicit supported lineRule".into()),
        };
        Ok(Self {
            before_twips: measure("w:before", 0)?,
            after_twips: measure("w:after", 0)?,
            line,
        })
    }

    pub(super) fn over(self, base: Self) -> Self {
        Self {
            before_twips: self.before_twips.or(base.before_twips),
            after_twips: self.after_twips.or(base.after_twips),
            line: self.line.or(base.line),
        }
    }

    pub(super) fn for_body(
        self,
        paragraph: &Node,
        named_faces: bool,
    ) -> Result<Option<Self>, String> {
        let props = paragraph.child("w:pPr");
        let spacing = props.and_then(|props| props.child("w:spacing"));
        if spacing.and_then(|spacing| spacing.get("w:lineRule")) == Some("auto")
            && self.line.is_none()
        {
            // Do not extend the existing direct-only auto line profile.
            return Err("expected explicit positive atLeast line spacing".into());
        }
        if self == Self::default() {
            return Ok(None);
        }
        let ordinary = props.is_none_or(|props| {
            props
                .elements()
                .all(|prop| matches!(prop.name.as_str(), "w:pStyle" | "w:spacing" | "w:sectPr"))
        }) && paragraph
            .elements()
            .filter(|node| node.name != "w:pPr")
            .all(|run| {
                run.name == "w:r"
                    && run.elements().all(|item| match item.name.as_str() {
                        "w:rPr" => item.elements().all(|prop| {
                            prop.name == "w:sz" || named_faces && prop.name == "w:rFonts"
                        }),
                        "w:t" | "w:cr" => true,
                        "w:br" => matches!(item.get("w:type"), None | Some("textWrapping")),
                        _ => false,
                    })
            });
        if !ordinary {
            return Err(
                "inherited spacing requires ordinary sized body text and line breaks".into(),
            );
        }
        let direct = spacing
            .map(|node| Self::read(node, true))
            .transpose()?
            .unwrap_or_default();
        Ok(Some(direct.over(self)))
    }
}
