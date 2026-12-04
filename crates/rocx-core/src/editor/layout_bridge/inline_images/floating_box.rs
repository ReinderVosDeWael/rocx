//! Page-relative placement declarations for a foreground, no-wrap text box.

use crate::xml::Content;

use super::{Check, Children, Node, exact, leaf, shape};

/// Read only the authored subset. The caller checks `wp:wrapNone`,
/// the tail of the anchor, and the actual text box.
pub(super) fn position(anchor: &Node, simple: &Node, h: &Node, v: &Node) -> Check<[i32; 2]> {
    shape(
        anchor,
        "wp:anchor",
        &[
            "simplePos",
            "relativeHeight",
            "behindDoc",
            "locked",
            "layoutInCell",
            "allowOverlap",
        ],
        Children::Elements,
    )?;
    for name in ["simplePos", "behindDoc", "locked", "layoutInCell"] {
        if !matches!(anchor.get(name), Some("0" | "false")) {
            return Err(format!("floating text box requires {name}=false"));
        }
    }
    if !matches!(anchor.get("allowOverlap"), Some("1" | "true"))
        || anchor
            .get("relativeHeight")
            .and_then(|v| v.parse::<u32>().ok())
            .is_none()
    {
        return Err("floating text box requires allowOverlap and a relativeHeight".into());
    }
    leaf(simple, "wp:simplePos", &["x", "y"])?;
    if simple.get("x") != Some("0") || simple.get("y") != Some("0") {
        return Err("floating text box requires a zero simple position".into());
    }
    Ok([offset(h, "wp:positionH")?, offset(v, "wp:positionV")?])
}

fn offset(position: &Node, tag: &str) -> Check<i32> {
    shape(position, tag, &["relativeFrom"], Children::Elements)?;
    if position.get("relativeFrom") != Some("page") {
        return Err("floating text box offsets must be relative to the page".into());
    }
    let [offset] = exact(position)?;
    shape(offset, "wp:posOffset", &[], Children::Text)?;
    let text = offset
        .children
        .iter()
        .filter_map(|child| match child {
            Content::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    let emu = text
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (0..=i64::from(i32::MAX)).contains(value))
        .ok_or("floating text box requires a nonnegative page offset")?;
    Ok(((emu * 64 + 6350) / 12700) as i32)
}
