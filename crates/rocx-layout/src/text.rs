use std::mem::size_of;

use rustybuzz::{Direction, Face, Language, UnicodeBuffer};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Caret, FacePlan, FaceSpan, Glyph, LatinLanguage, Line, SizeSpan, Widths};

#[derive(Debug)]
pub(crate) struct Shaped {
    hard_lines: Vec<HardLine>,
    scale: Scale,
}

impl Shaped {
    pub(crate) fn heap_bytes(&self) -> usize {
        self.hard_lines.capacity() * size_of::<HardLine>()
            + self
                .hard_lines
                .iter()
                .map(HardLine::heap_bytes)
                .sum::<usize>()
    }
}

#[derive(Clone, Debug)]
struct HardLine {
    glyphs: Vec<PositionedGlyph>,
    carets: Vec<PositionedCaret>,
    breaks: Vec<Break>,
    tabs: Vec<Tab>,
}

impl HardLine {
    fn heap_bytes(&self) -> usize {
        self.glyphs.capacity() * size_of::<PositionedGlyph>()
            + self.carets.capacity() * size_of::<PositionedCaret>()
            + self.breaks.capacity() * size_of::<Break>()
            + self.tabs.capacity() * size_of::<Tab>()
    }
}

// Pens and carets are numerators over the face's UPEM. Keep glyph-local
// metrics in design units so each can be scaled using its own font size.
#[derive(Clone, Debug)]
struct PositionedGlyph {
    pen: i128,
    id: u32,
    font_slot: u8,
    x: i32,
    y: i32,
    advance: i32,
    cluster: u32,
    font_size: i32,
}

#[derive(Clone, Debug)]
struct PositionedCaret {
    offset: u32,
    x: i128,
    kind: CaretKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaretKind {
    Blank,
    SpaceGap,
    Content,
}

#[derive(Clone, Debug)]
struct Tab {
    caret: PositionedCaret,
    size: i32,
    decimal_separator: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabAlignment {
    Left,
    Center,
    Right,
    Decimal,
    /// Internal pattern, never combined with explicit stops.
    PeriodicLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TabStop {
    /// Absolute 1/64 point except for `PeriodicLeft`, which carries a twip pitch.
    pub position: i32,
    pub alignment: TabAlignment,
}

impl TabStop {
    pub(crate) fn periodic_left(twips: i32) -> Self {
        debug_assert!(twips > 0);
        Self {
            position: twips,
            alignment: TabAlignment::PeriodicLeft,
        }
    }
}

pub(crate) fn next_periodic_tab(twips: i32, x: i128, em: i128) -> i128 {
    // Solve round(n * twips * 16 / 5) > x / em. Round the final
    // stop once, not the interval, to avoid accumulating drift.
    let floor = x.div_euclid(em) + 1;
    let pitch = i128::from(twips) * 16;
    let n = ((floor * 5 - 2 + pitch - 1) / pitch).max(1);
    (n * pitch + 2) / 5
}

#[derive(Clone, Debug)]
struct Break {
    glyph: usize,
    caret: usize,
    preferred: bool,
}

#[derive(Debug)]
struct Scale {
    em: i32,
    default_size: i32,
}

impl Scale {
    fn to_layout(&self, scaled: i128) -> i128 {
        let em = i128::from(self.em);
        // Round nearest, ties away from zero.
        (scaled + scaled.signum() * (em / 2)) / em
    }
}

#[cfg(test)]
pub(crate) fn shape(text: &str, font: &[u8], size: i32) -> Result<Shaped, String> {
    shape_sized(text, font, size, &[])
}

pub(crate) fn shape_sized(
    text: &str,
    font: &[u8],
    default_size: i32,
    spans: &[SizeSpan],
) -> Result<Shaped, String> {
    shape_with_properties(text, font, default_size, spans, false, None)
}

fn shape_with_properties(
    text: &str,
    font: &[u8],
    default_size: i32,
    spans: &[SizeSpan],
    allow_tabs: bool,
    language: Option<LatinLanguage>,
) -> Result<Shaped, String> {
    shape_with_faces(
        text,
        ShapeFonts {
            bytes: [Some(font), None],
            plan: FacePlan::default(),
        },
        default_size,
        spans,
        allow_tabs,
        language,
    )
}

pub(super) struct ShapeFonts<'a> {
    pub(super) bytes: [Option<&'a [u8]>; 2],
    pub(super) plan: FacePlan<'a>,
}

pub(super) fn shape_with_faces(
    text: &str,
    fonts: ShapeFonts<'_>,
    default_size: i32,
    spans: &[SizeSpan],
    allow_tabs: bool,
    language: Option<LatinLanguage>,
) -> Result<Shaped, String> {
    if default_size <= 0 {
        return Err("font size must be positive".into());
    }
    let faces = fonts.bytes.map(|font| {
        font.map(|font| Face::from_slice(font, 0).ok_or("invalid font face at index 0"))
            .transpose()
    });
    let [first, second] = faces;
    let faces = [first?, second?];
    let em = face_at(&faces, fonts.plan.default)?.units_per_em();
    if faces.iter().flatten().any(|face| face.units_per_em() != em) {
        return Err("mixed font faces require equal units per em".into());
    }
    let language = language.map(|language| match language {
        LatinLanguage::EnUs => "en-US".parse::<Language>().expect("static nonempty tag"),
    });
    let mut scalar_count = 0;
    for ch in text.chars() {
        if !(supported(ch) || allow_tabs && ch == '\t') {
            return Err(format!(
                "unsupported text character U+{:04X} at scalar offset {scalar_count}",
                u32::from(ch)
            ));
        }
        scalar_count = next_scalar(scalar_count)?;
    }
    let coalesced = coalesce_sizes(spans, scalar_count)?;
    let mut spans = RunSpans {
        sizes: &coalesced,
        faces: fonts.plan.spans,
        default_slot: fonts.plan.default,
    };

    // split preserves leading, consecutive, and trailing empty hard lines.
    let mut hard_lines = Vec::new();
    let mut start = 0;
    let mut parts = text.split('\n').peekable();
    while let Some(part) = parts.next() {
        let (line, end) = shape_hard_line(
            part,
            start,
            &faces,
            default_size,
            &mut spans,
            language.as_ref(),
        )?;
        hard_lines.push(line);
        if parts.peek().is_some() {
            start = next_scalar(end)?;
        }
    }
    Ok(Shaped {
        hard_lines,
        scale: Scale { em, default_size },
    })
}

fn face_at<'a, 'font>(
    faces: &'a [Option<Face<'font>>; 2],
    slot: u8,
) -> Result<&'a Face<'font>, String> {
    faces
        .get(usize::from(slot))
        .and_then(Option::as_ref)
        .ok_or_else(|| format!("unavailable font slot {slot}"))
}

fn coalesce_sizes(spans: &[SizeSpan], scalar_count: u32) -> Result<Vec<SizeSpan>, String> {
    let mut coalesced: Vec<SizeSpan> = Vec::new();
    let mut previous_end = 0;
    for &SizeSpan { end, size } in spans {
        if size <= 0 {
            return Err("font size must be positive".into());
        }
        if end <= previous_end || end > scalar_count {
            return Err(format!("invalid font size span end at scalar offset {end}"));
        }
        if let Some(last) = coalesced.last_mut()
            && last.size == size
        {
            last.end = end;
        } else {
            coalesced.push(SizeSpan { end, size });
        }
        previous_end = end;
    }
    if !spans.is_empty() && previous_end != scalar_count {
        return Err("font size spans do not cover all text scalars".into());
    }
    Ok(coalesced)
}

fn supported(ch: char) -> bool {
    // Deliberately not a claim of general LTR support: Latin, selected common
    // punctuation, combining accents and standalone pictographs. In particular
    // exclude bidi controls, tabs, non-LF separators, SHY, CGJ, ZWJ and VS.
    matches!(ch,
        '\n' | ' '..='~' | '\u{00a0}'..='\u{00ac}' | '\u{00ae}'..='\u{024f}'
        | '\u{0300}'..='\u{034e}' | '\u{0350}'..='\u{036f}'
        | '\u{1e00}'..='\u{1eff}' | '\u{2010}'..='\u{2015}'
        | '\u{2018}'..='\u{201f}' | '\u{2022}' | '\u{2026}'
        | '\u{1f600}'..='\u{1f64f}'
    )
}

fn next_scalar(offset: u32) -> Result<u32, String> {
    offset.checked_add(1).ok_or("too many text scalars".into())
}

struct Grapheme<'a> {
    text: &'a str,
    start: u32,
    size: i32,
    slot: u8,
}

impl Grapheme<'_> {
    fn no_break(&self) -> bool {
        self.text.starts_with(['\u{00a0}', '\u{2011}'])
    }
}

struct RunSpans<'a> {
    sizes: &'a [SizeSpan],
    faces: &'a [FaceSpan],
    default_slot: u8,
}

fn shape_hard_line(
    text: &str,
    start: u32,
    faces: &[Option<Face<'_>>; 2],
    default_size: i32,
    spans: &mut RunSpans<'_>,
    language: Option<&Language>,
) -> Result<(HardLine, u32), String> {
    let mut graphemes = Vec::new();
    let mut end = start;
    for grapheme in text.graphemes(true) {
        // A span can end at or before this offset (e.g. a size span on LF).
        while spans.sizes.first().is_some_and(|span| span.end <= end) {
            spans.sizes = &spans.sizes[1..];
        }
        while spans.faces.first().is_some_and(|span| span.end <= end) {
            spans.faces = &spans.faces[1..];
        }
        let span = spans.sizes.first();
        let face_span = spans.faces.first();
        graphemes.push(Grapheme {
            text: grapheme,
            start: end,
            size: span.map_or(default_size, |span| span.size),
            slot: face_span.map_or(spans.default_slot, |span| span.slot),
        });
        for _ in grapheme.chars() {
            end = next_scalar(end)?;
        }
        if let Some(span) = span
            && span.end < end
        {
            return Err(format!(
                "font size changes inside a grapheme at scalar offset {}",
                span.end
            ));
        }
        if let Some(span) = face_span
            && span.end < end
        {
            return Err(format!(
                "font face changes inside a grapheme at scalar offset {}",
                span.end
            ));
        }
    }

    let mut line = HardLine {
        glyphs: Vec::new(),
        carets: Vec::new(),
        breaks: vec![Break {
            glyph: 0,
            caret: 0,
            preferred: false,
        }],
        tabs: Vec::new(),
    };
    if text.is_empty() {
        line.carets.push(PositionedCaret {
            offset: start,
            x: 0,
            kind: CaretKind::Blank,
        });
        return Ok((line, end));
    }
    let mut runs = graphemes
        .chunk_by(|a, b| a.size == b.size && a.slot == b.slot && a.text != "\t" && b.text != "\t")
        .peekable();
    let mut pen = 0;
    let mut previous = None;
    while let Some(run) = runs.next() {
        if run[0].text == "\t" {
            let tab = PositionedCaret {
                offset: run[0].start,
                x: pen,
                kind: CaretKind::Blank,
            };
            line.tabs.push(Tab {
                caret: tab.clone(),
                size: run[0].size,
                decimal_separator: None,
            });
            line.carets.push(tab);
            previous = None;
            continue;
        }
        let run_end = runs.peek().map_or(end, |next| next[0].start);
        pen = shape_run(
            &mut line,
            face_at(faces, run[0].slot)?,
            run,
            run_end,
            previous,
            pen,
            language,
        )?;
        previous = run.last();
    }
    line.breaks.push(Break {
        glyph: line.glyphs.len(),
        caret: line.carets.len(),
        preferred: true,
    });
    line.carets.push(PositionedCaret {
        offset: end,
        x: pen,
        kind: CaretKind::Blank,
    });
    // Record the field's scalar syntax independently of the selected tab
    // mode. Changing a stop must not change shaping or its cache key.
    for (tab, field) in line.tabs.iter_mut().zip(text.split('\t').skip(1)) {
        tab.decimal_separator = decimal_separator(tab.caret.offset, field);
    }
    Ok((line, end))
}

fn decimal_separator(tab: u32, field: &str) -> Option<u32> {
    let (integer, fraction) = field.split_once('.')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(integer) || !digits(fraction) {
        return None;
    }
    // ASCII digits: the byte length is also the scalar count.
    tab.checked_add(1)?
        .checked_add(u32::try_from(integer.len()).ok()?)
}

fn shape_run<'a>(
    line: &mut HardLine,
    face: &Face<'_>,
    run: &'a [Grapheme<'a>],
    end: u32,
    mut previous: Option<&'a Grapheme<'a>>,
    mut pen: i128,
    language: Option<&Language>,
) -> Result<i128, String> {
    let start = run[0].start;
    let font_size = run[0].size;
    let factor = i128::from(font_size);
    let mut buffer = UnicodeBuffer::new();
    for grapheme in run {
        for ch in grapheme.text.chars() {
            buffer.add(ch, grapheme.start);
        }
    }
    buffer.set_direction(Direction::LeftToRight);
    buffer.set_script(rustybuzz::script::LATIN);
    if let Some(language) = language {
        buffer.set_language(language.clone());
    }
    let output = rustybuzz::shape(face, &[], buffer);
    let infos = output.glyph_infos();
    let positions = output.glyph_positions();
    if infos.first().map(|info| info.cluster) != Some(start) {
        return Err(format!("invalid shaping clusters at scalar offset {start}"));
    }

    let mut remaining_graphemes = run;
    let mut glyph_index = 0;
    let groups = infos.chunk_by(|a, b| a.cluster == b.cluster);
    for group in groups {
        let offset = group[0].cluster;
        let next_glyph = glyph_index + group.len();
        let limit = infos.get(next_glyph).map_or(end, |info| info.cluster);
        let count = remaining_graphemes
            .iter()
            .take_while(|g| g.start < limit)
            .count();
        if count == 0
            || remaining_graphemes[0].start != offset
            || (limit != end && remaining_graphemes.get(count).map(|g| g.start) != Some(limit))
        {
            return Err(format!(
                "invalid shaping clusters at scalar offset {offset}"
            ));
        }
        let (cluster_graphemes, rest) = remaining_graphemes.split_at(count);
        remaining_graphemes = rest;
        // Carry text context across face/size seams without turning them into
        // preferred breaks or bypassing either side of a no-break character.
        if let Some(previous) = previous
            && !previous.no_break()
            && !cluster_graphemes[0].no_break()
            && group.iter().all(|info| !info.unsafe_to_break())
        {
            line.breaks.push(Break {
                glyph: line.glyphs.len(),
                caret: line.carets.len(),
                preferred: previous.text == " ",
            });
        }
        let cluster_x = pen;
        for (info, pos) in group.iter().zip(&positions[glyph_index..next_glyph]) {
            if info.glyph_id == 0 {
                return Err(format!("missing font glyph at scalar offset {offset}"));
            }
            if pos.x_advance < 0 || pos.y_advance != 0 {
                return Err(format!(
                    "unsupported glyph advance at scalar offset {offset}"
                ));
            }
            line.glyphs.push(PositionedGlyph {
                id: info.glyph_id,
                font_slot: run[0].slot,
                pen,
                x: pos.x_offset,
                y: pos.y_offset,
                advance: pos.x_advance,
                cluster: offset,
                font_size,
            });
            // At most u32 scalars, with i32 sizes and glyph advances;
            // the wide accumulator keeps the whole line unrounded.
            pen += i128::from(pos.x_advance) * factor;
        }
        glyph_index = next_glyph;
        let cluster_units = (pen - cluster_x) / factor;
        for (i, grapheme) in cluster_graphemes.iter().enumerate() {
            // Interpolate only between graphemes in a shaping cluster (e.g.
            // an ffi ligature), retaining the uniform design-unit rounding.
            let advance = cluster_units * i as i128 / count as i128;
            line.carets.push(PositionedCaret {
                offset: grapheme.start,
                x: cluster_x + advance * factor,
                kind: if count == 1 && grapheme.text == " " {
                    CaretKind::SpaceGap
                } else if grapheme.text.chars().all(char::is_whitespace) {
                    CaretKind::Blank
                } else {
                    CaretKind::Content
                },
            });
        }
        previous = cluster_graphemes.last();
    }
    Ok(pen)
}

pub(crate) fn wrap_widths(shaped: &Shaped, widths: Widths) -> Result<Vec<Line>, String> {
    wrap_with_tabs(shaped, widths, &[])
}

pub(crate) fn wrap_with_tabs(
    shaped: &Shaped,
    widths: Widths,
    stops: &[TabStop],
) -> Result<Vec<Line>, String> {
    wrap_rows(shaped, widths, stops, false)
}

pub(crate) fn wrap_justified(shaped: &Shaped, widths: Widths) -> Result<Vec<Line>, String> {
    wrap_rows(shaped, widths, &[], true)
}

fn wrap_rows(
    shaped: &Shaped,
    widths: Widths,
    stops: &[TabStop],
    justify: bool,
) -> Result<Vec<Line>, String> {
    if widths.first <= 0 || widths.rest <= 0 {
        return Err("wrap width must be positive".into());
    }
    let mut lines = Vec::new();
    for line in &shaped.hard_lines {
        if !line.tabs.is_empty() {
            let width = if lines.is_empty() {
                widths.first
            } else {
                widths.rest
            };
            lines.push(materialize_tabbed(line, &shaped.scale, width, stops)?);
            continue;
        }
        let mut start = 0;
        loop {
            let from = &line.breaks[start];
            let remaining = &line.breaks[start + 1..];
            if remaining.is_empty() {
                lines.push(materialize(line, from, from, &shaped.scale)?);
                break;
            }

            // Prefer ordinary space breaks, with spaces retained in geometry.
            // For an overlong word, fill to a safe cluster boundary; when
            // nothing fits, overflow the smallest indivisible nonempty span.
            // The first width belongs to the first visual row, even if empty.
            let width = if lines.is_empty() {
                widths.first
            } else {
                widths.rest
            };
            let origin = line.carets[from.caret].x;
            let fitting = remaining.partition_point(|b| {
                shaped.scale.to_layout(line.carets[b.caret].x - origin) <= i128::from(width)
            });
            let relative_end = remaining[..fitting]
                .iter()
                .rposition(|b| b.preferred)
                .unwrap_or_else(|| fitting.saturating_sub(1));
            let to = &remaining[relative_end];
            let mut row = materialize(line, from, to, &shaped.scale)?;
            if justify && relative_end + 1 < remaining.len() && row.width < width {
                justify_row(&mut row, &line.carets[from.caret..to.caret], width)?;
            }
            lines.push(row);
            start += relative_end + 1;
            if start + 1 == line.breaks.len() {
                break;
            }
        }
    }
    Ok(lines)
}

fn justify_row(row: &mut Line, starts: &[PositionedCaret], width: i32) -> Result<(), String> {
    let Some(first) = starts.iter().position(|c| c.kind == CaretKind::Content) else {
        return Ok(());
    };
    let last = starts
        .iter()
        .rposition(|c| c.kind == CaretKind::Content)
        .unwrap();
    let gaps = starts[first..last]
        .iter()
        .filter(|c| c.kind == CaretKind::SpaceGap)
        .count();
    if gaps == 0 {
        return Ok(());
    }

    // Distribute rounded units in scalar order after choosing the break.
    // Glyph origins, space advances and carets all use the same shift.
    let slack = (width - row.width) as usize;
    let share = (slack / gaps) as i32;
    let mut remainder = slack % gaps;
    let mut shift = 0;
    let mut clusters = row
        .glyphs
        .chunk_by_mut(|a, b| a.cluster == b.cluster)
        .peekable();
    for (i, (start, caret)) in starts.iter().zip(&mut row.carets).enumerate() {
        caret.x += shift;
        if clusters
            .peek()
            .is_some_and(|glyphs| glyphs[0].cluster == caret.offset)
        {
            let glyphs = clusters.next().unwrap();
            for glyph in &mut *glyphs {
                glyph.x = coordinate(i128::from(glyph.x) + i128::from(shift))?;
            }
            if (first..last).contains(&i) && start.kind == CaretKind::SpaceGap {
                let extra = share + i32::from(remainder != 0);
                remainder = remainder.saturating_sub(1);
                let glyph = glyphs.last_mut().unwrap();
                glyph.advance = coordinate(i128::from(glyph.advance) + i128::from(extra))?;
                shift += extra;
            }
        }
    }
    debug_assert_eq!(shift as usize, slack);
    row.carets.last_mut().unwrap().x += shift;
    row.width = width;
    Ok(())
}

fn materialize_tabbed(
    line: &HardLine,
    scale: &Scale,
    width: i32,
    stops: &[TabStop],
) -> Result<Line, String> {
    if line.tabs.len() != 1
        && stops
            .iter()
            .any(|stop| stop.alignment == TabAlignment::Decimal)
    {
        return Err("decimal tabs require one tab per tabbed hard row".into());
    }
    let mut expanded = line.clone();
    let em = i128::from(scale.em);
    let mut shift = 0;
    let mut glyphs = expanded.glyphs.iter_mut().peekable();
    let mut carets = expanded.carets.iter_mut().peekable();
    for (index, tab) in line.tabs.iter().enumerate() {
        let offset = tab.caret.offset;
        while glyphs.peek().is_some_and(|glyph| glyph.cluster < offset) {
            glyphs.next().unwrap().pen += shift;
        }
        while carets.peek().is_some_and(|caret| caret.offset <= offset) {
            carets.next().unwrap().x += shift;
        }
        let x = tab.caret.x + shift;
        let stop = if let [
            TabStop {
                position,
                alignment: TabAlignment::PeriodicLeft,
            },
        ] = stops
        {
            let result = next_periodic_tab(*position, x, em);
            if result > i128::from(width) {
                return Err(format!("no default tab stop at scalar {offset}"));
            }
            TabStop {
                position: coordinate(result)?,
                alignment: TabAlignment::Left,
            }
        } else {
            *stops
                .get(stops.partition_point(|stop| i128::from(stop.position) * em <= x))
                .filter(|stop| stop.position <= width)
                .ok_or_else(|| format!("no explicit tab stop at scalar {offset}"))?
        };
        // The unexpanded caret at the next tab (or row end) is the field's
        // advance, including spaces and any run-size seams, but no tab gaps.
        let field_end = line
            .tabs
            .get(index + 1)
            .map_or_else(|| line.carets.last().unwrap().x, |next| next.caret.x);
        let field_width = field_end - tab.caret.x;
        let inset = match stop.alignment {
            TabAlignment::Left => 0,
            TabAlignment::Center => field_width / 2,
            TabAlignment::Right => field_width,
            TabAlignment::Decimal => {
                let separator = tab.decimal_separator.ok_or_else(|| {
                    format!("decimal tab at scalar {offset} requires a field of ASCII digits, a period, and ASCII digits")
                })?;
                decimal_inset(line, separator)? - tab.caret.x
            }
            TabAlignment::PeriodicLeft => unreachable!("resolved to a concrete stop"),
        };
        let field_start = i128::from(stop.position) * em - inset;
        if stop.alignment != TabAlignment::Left
            && scale.to_layout(field_start) <= scale.to_layout(x)
        {
            let mode = if stop.alignment == TabAlignment::Decimal {
                "decimal"
            } else {
                "center or right"
            };
            return Err(format!(
                "{mode} tab has no positive selectable advance at scalar {offset}"
            ));
        }
        shift += field_start - x;
    }
    for glyph in glyphs {
        glyph.pen += shift;
    }
    for caret in carets {
        caret.x += shift;
    }
    if scale.to_layout(expanded.carets.last().unwrap().x) > i128::from(width) {
        return Err("tabbed hard row would require soft wrapping".into());
    }
    let mut placed = materialize(
        &expanded,
        &expanded.breaks[0],
        expanded.breaks.last().unwrap(),
        scale,
    )?;
    let tab_size = line.tabs.iter().map(|tab| tab.size).max().unwrap();
    placed.font_size = if placed.glyphs.is_empty() {
        tab_size
    } else {
        placed.font_size.max(tab_size)
    };
    Ok(placed)
}

fn decimal_inset(line: &HardLine, separator: u32) -> Result<i128, String> {
    // Do not align to an interpolated caret inside a ligature: the period
    // must have its own shaping cluster.
    let cluster_exists = |offset| {
        line.glyphs
            .binary_search_by_key(&offset, |glyph| glyph.cluster)
            .is_ok()
    };
    if cluster_exists(separator)
        && cluster_exists(separator + 1)
        && let Ok(index) = line
            .carets
            .binary_search_by_key(&separator, |caret| caret.offset)
    {
        return Ok(line.carets[index].x);
    }
    Err(format!(
        "decimal separator at scalar {separator} must have a distinct glyph cluster"
    ))
}

fn coordinate(value: i128) -> Result<i32, String> {
    i32::try_from(value).map_err(|_| "line coordinates overflow".into())
}

fn materialize(line: &HardLine, start: &Break, end: &Break, scale: &Scale) -> Result<Line, String> {
    let origin = &line.carets[start.caret];
    let limit = &line.carets[end.caret];
    let mut font_size = None;
    let glyphs = line.glyphs[start.glyph..end.glyph]
        .iter()
        .map(|glyph| {
            font_size = font_size.max(Some(glyph.font_size));
            let pen = glyph.pen - origin.x;
            let factor = i128::from(glyph.font_size);
            let advance =
                scale.to_layout(pen + i128::from(glyph.advance) * factor) - scale.to_layout(pen);
            Ok(Glyph {
                id: glyph.id,
                font_slot: glyph.font_slot,
                x: coordinate(scale.to_layout(pen + i128::from(glyph.x) * factor))?,
                // rustybuzz uses y-up; line coordinates use y-down from baseline.
                y: coordinate(scale.to_layout(-i128::from(glyph.y) * factor))?,
                advance: coordinate(advance)?,
                cluster: glyph.cluster,
                font_size: glyph.font_size,
            })
        })
        .collect::<Result<_, String>>()?;
    let carets = line.carets[start.caret..=end.caret]
        .iter()
        .map(|caret| {
            Ok(Caret {
                offset: caret.offset,
                x: coordinate(scale.to_layout(caret.x - origin.x))?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Line {
        start: origin.offset,
        end: limit.offset,
        width: coordinate(scale.to_layout(limit.x - origin.x))?,
        font_size: font_size.unwrap_or(scale.default_size),
        glyphs,
        carets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
    const SIZE: i32 = 12 * 64;

    fn wrap(shaped: &Shaped, width: i32) -> Result<Vec<Line>, String> {
        wrap_widths(
            shaped,
            Widths {
                first: width,
                rest: width,
            },
        )
    }

    fn layout(text: &str, width: i32) -> Vec<Line> {
        wrap(&shape(text, FONT, SIZE).unwrap(), width).unwrap()
    }

    #[test]
    fn justification_distributes_remainder_in_scalar_order() {
        let prefix = "  A  é\u{00a0}😀 x\u{0323} \u{0323}A ";
        let shaped = shape(&format!("{prefix}ZZZ"), FONT, SIZE).unwrap();
        let widths = Widths {
            first: layout(prefix, i32::MAX)[0].width + 5,
            rest: 3_000,
        };
        let plain = wrap_widths(&shaped, widths).unwrap();
        let justified = wrap_justified(&shaped, widths).unwrap();
        assert_eq!(plain.len(), 2);
        assert_eq!((plain[0].start, plain[0].end), (0, 15));
        assert_eq!(
            plain[0].carets.iter().map(|c| c.offset).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 13, 14, 15]
        );
        let mut expected = plain[0].clone();
        expected.width = widths.first;
        let shift = |offset| match offset {
            0..=3 => 0,
            4 => 2,
            5..=8 => 4,
            _ => 5,
        };
        for caret in &mut expected.carets {
            caret.x += shift(caret.offset);
        }
        for glyph in &mut expected.glyphs {
            glyph.x += shift(glyph.cluster);
            glyph.advance += match glyph.cluster {
                3 | 4 => 2,
                8 => 1,
                _ => 0,
            };
        }
        assert_eq!(justified[0], expected);
        assert_eq!(justified[1], plain[1]);
    }

    #[test]
    fn justification_leaves_hard_final_and_gapless_rows_untouched() {
        let text = "A\u{00a0}A Z\nA A W A\nA A\n";
        let first = layout("A\u{00a0}A ", i32::MAX)[0].width + 5;
        let rest = layout("A A ", i32::MAX)[0].width + 7;
        let widths = Widths { first, rest };
        let shaped = shape(text, FONT, SIZE).unwrap();
        let plain = wrap_widths(&shaped, widths).unwrap();
        let justified = wrap_justified(&shaped, widths).unwrap();
        assert_eq!(
            justified
                .iter()
                .map(|r| (r.start, r.end))
                .collect::<Vec<_>>(),
            [(0, 4), (4, 5), (6, 10), (10, 13), (14, 17), (18, 18)]
        );
        assert_eq!(justified[2].width, rest);
        assert_eq!(justified[2].width - plain[2].width, 7);
        for i in [0, 1, 3, 4, 5] {
            assert_eq!(justified[i], plain[i]);
        }
    }

    #[test]
    fn aligned_empty_fields_land_on_the_stop_and_centered_overflow_does_not_wrap() {
        let stops = [
            TabStop {
                position: 1200,
                alignment: TabAlignment::Center,
            },
            TabStop {
                position: 2400,
                alignment: TabAlignment::Right,
            },
            TabStop {
                position: 3200,
                alignment: TabAlignment::Right,
            },
        ];
        let shaped = shape_with_properties("A\t\tB\t", FONT, SIZE, &[], true, None).unwrap();
        let lines = wrap_with_tabs(
            &shaped,
            Widths {
                first: 3200,
                rest: 3200,
            },
            &stops,
        )
        .unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].glyphs.len(), 2);
        for (offset, x) in [(2, 1200), (4, 2400), (5, 3200)] {
            assert_eq!(lines[0].carets[offset].offset, offset as u32);
            assert_eq!(lines[0].carets[offset].x, x);
        }

        let shaped = shape_with_properties("A\tB", FONT, SIZE, &[], true, None).unwrap();
        let error = wrap_with_tabs(
            &shaped,
            Widths {
                first: 1200,
                rest: 1200,
            },
            &stops[..1],
        )
        .unwrap_err();
        assert_eq!(error, "tabbed hard row would require soft wrapping");
    }

    #[test]
    fn decimal_tabs_reject_unqualified_fields_gaps_and_wrapping() {
        let layout = |text: &str, position, width| {
            wrap_with_tabs(
                &shape_with_properties(text, FONT, SIZE, &[], true, None).unwrap(),
                Widths {
                    first: width,
                    rest: width,
                },
                &[TabStop {
                    position,
                    alignment: TabAlignment::Decimal,
                }],
            )
        };
        for field in ["", "1.", ".1", "1,2", "-1.2", "1.2.3", "1.2 ", "1.2x"] {
            assert!(
                layout(&format!("A\t{field}"), 2560, 3840)
                    .unwrap_err()
                    .contains("requires a field of ASCII digits")
            );
        }
        assert_eq!(
            layout("A\t1.2\t3.4", 2560, 3840).unwrap_err(),
            "decimal tabs require one tab per tabbed hard row"
        );
        assert_eq!(
            layout("A\t12.3", 600, 3840).unwrap_err(),
            "decimal tab has no positive selectable advance at scalar 1"
        );
        assert_eq!(
            layout("A\t12.3456", 2560, 3840).unwrap_err(),
            "tabbed hard row would require soft wrapping"
        );
    }

    #[test]
    fn equal_sizes_preserve_ligatures_kerning_and_graphemes_across_spans() {
        let text = "ffi AV x\u{0323}";
        let spans = [1, 5, 8, 9].map(|end| SizeSpan { end, size: SIZE });
        let shaped = shape_sized(text, FONT, SIZE * 2, &spans).unwrap();
        for width in [1, i32::MAX] {
            assert_eq!(wrap(&shaped, width).unwrap(), layout(text, width));
        }
    }

    #[test]
    fn default_latin_shaping_applies_kerning_on_both_sides_of_a_half_point_threshold() {
        const PAIRS: &str = "AVAVAVAVAVAV";
        let enabled: rustybuzz::Feature = "kern=1".parse().unwrap();
        let disabled: rustybuzz::Feature = "kern=0".parse().unwrap();
        for (name, font) in [
            ("DejaVu", FONT),
            (
                "Noto",
                include_bytes!("../tests/fonts/NotoSans-subset.ttf").as_slice(),
            ),
        ] {
            let face = Face::from_slice(font, 0).unwrap();
            let positions = |features: &[rustybuzz::Feature]| {
                let mut buffer = UnicodeBuffer::new();
                for (index, ch) in PAIRS.chars().enumerate() {
                    buffer.add(ch, index.try_into().unwrap());
                }
                buffer.set_direction(Direction::LeftToRight);
                buffer.set_script(rustybuzz::script::LATIN);
                rustybuzz::shape(&face, features, buffer)
            };
            let default = positions(&[]);
            let on = positions(&[enabled]);
            let off = positions(&[disabled]);
            let signature = |buffer: &rustybuzz::GlyphBuffer| {
                buffer
                    .glyph_infos()
                    .iter()
                    .zip(buffer.glyph_positions())
                    .map(|(g, p)| {
                        (
                            g.glyph_id,
                            g.cluster,
                            p.x_advance,
                            p.y_advance,
                            p.x_offset,
                            p.y_offset,
                        )
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(signature(&default), signature(&on));
            let advance = |buffer: &rustybuzz::GlyphBuffer| {
                buffer
                    .glyph_positions()
                    .iter()
                    .map(|g| g.x_advance)
                    .sum::<i32>()
            };
            let units_on = advance(&on);
            let units_off = advance(&off);
            assert!(units_on < units_off, "{name}");
            // Compare effective sizes just below, exactly at, and just above a
            // hypothetical w:kern=24 (12 pt). The current path never disables
            // the OpenType feature, even below that threshold.
            let em = face.units_per_em();
            for half_points in [23, 24, 25] {
                let size = half_points * 32;
                let scale = |units| (units * size + em / 2) / em;
                let shaped = shape_sized(PAIRS, font, size, &[]).unwrap();
                let width = wrap(&shaped, i32::MAX).unwrap()[0].width;
                assert_eq!(width, scale(units_on), "{name}, {half_points}");
                assert!(width < scale(units_off), "{name}, {half_points}");
                println!(
                    "{name} {half_points} half-points: default/on {width}, off {}",
                    scale(units_off)
                );
            }
        }
    }

    #[test]
    fn mixed_sizes_round_at_line_origin_not_at_each_span() {
        let sizes = [SIZE, SIZE + 1];
        let spans = [
            SizeSpan {
                end: 1,
                size: sizes[0],
            },
            SizeSpan {
                end: 2,
                size: sizes[1],
            },
        ];
        let shaped = shape_sized("WW", FONT, SIZE * 2, &spans).unwrap();
        let lines = wrap(&shaped, i32::MAX).unwrap();
        let line = &lines[0];
        let face = Face::from_slice(FONT, 0).unwrap();
        let units = i32::from(
            face.glyph_hor_advance(face.glyph_index('W').unwrap())
                .unwrap(),
        );
        let em = face.units_per_em();
        let width = |size| (units * size + em / 2) / em;
        assert_eq!(line.font_size, sizes[1]);
        assert_eq!(line.width, width(sizes.iter().sum()));
        assert_ne!(line.width, width(sizes[0]) + width(sizes[1]));
        assert_eq!(line.glyphs[0].font_size, sizes[0]);
        assert_eq!(line.glyphs[1].font_size, sizes[1]);
        assert_eq!(line.glyphs[1].x, width(sizes[0]));
        assert_eq!(line.glyphs[1].advance, line.width - width(sizes[0]));
        assert_eq!(line.carets[1].x, line.glyphs[1].x);
        assert_eq!(line.carets[2].x, line.width);

        let wrapped = wrap(&shaped, width(sizes[1])).unwrap();
        assert_eq!(wrapped.len(), 2);
        for (line, size) in wrapped.iter().zip(sizes) {
            assert_eq!((line.font_size, line.width), (size, width(size)));
            assert_eq!(line.glyphs[0].x, 0);
            assert_eq!(line.glyphs[0].advance, width(size));
        }
    }

    #[test]
    fn size_changes_must_land_on_grapheme_boundaries() {
        let text = "😀x\u{0323}";
        let span = |end, size| SizeSpan { end, size };
        let error = shape_sized(text, FONT, SIZE, &[span(2, SIZE), span(3, SIZE + 1)]).unwrap_err();
        assert!(error.contains("inside a grapheme at scalar offset 2"));

        let shaped = shape_sized(text, FONT, SIZE, &[span(1, SIZE), span(3, SIZE + 1)]).unwrap();
        let lines = wrap(&shaped, i32::MAX).unwrap();
        let offsets: Vec<_> = lines[0].carets.iter().map(|caret| caret.offset).collect();
        assert_eq!(offsets, [0, 1, 3]);
        assert_eq!(lines[0].glyphs.last().unwrap().font_size, SIZE + 1);

        for invalid in [
            vec![span(2, SIZE)],
            vec![span(4, SIZE)],
            vec![span(1, SIZE), span(1, SIZE), span(3, SIZE)],
            vec![span(3, 0)],
        ] {
            assert!(shape_sized(text, FONT, SIZE, &invalid).is_err());
        }
    }

    #[test]
    fn wrap_prefers_spaces_and_preserves_no_break_text_across_size_seams() {
        let spans = [
            SizeSpan { end: 3, size: SIZE },
            SizeSpan {
                end: 5,
                size: SIZE * 2,
            },
        ];
        let shaped = shape_sized("W WWW", FONT, SIZE, &spans).unwrap();
        let width = layout("W W", i32::MAX)[0].width;
        let lines = wrap(&shaped, width).unwrap();
        assert_eq!((lines[0].end, lines[0].font_size), (2, SIZE));
        assert_eq!((lines[1].end, lines[1].font_size), (3, SIZE));
        assert_eq!((lines[2].end, lines[2].font_size), (4, SIZE * 2));

        for text in ["W\u{00a0}W", "W\u{2011}W"] {
            let spans = [
                SizeSpan { end: 1, size: SIZE },
                SizeSpan {
                    end: 2,
                    size: SIZE * 2,
                },
                SizeSpan { end: 3, size: SIZE },
            ];
            let shaped = shape_sized(text, FONT, SIZE, &spans).unwrap();
            assert_eq!(wrap(&shaped, 1).unwrap(), wrap(&shaped, i32::MAX).unwrap());
            assert_eq!(wrap(&shaped, 1).unwrap().len(), 1);
        }
    }

    #[test]
    fn lf_is_not_a_contributing_span_on_empty_or_nonempty_lines() {
        let spans = [
            SizeSpan {
                end: 1,
                size: SIZE * 3,
            },
            SizeSpan { end: 2, size: SIZE },
            SizeSpan {
                end: 3,
                size: SIZE * 4,
            },
        ];
        let shaped = shape_sized("\nW\n", FONT, SIZE * 2, &spans).unwrap();
        let lines = wrap(&shaped, i32::MAX).unwrap();
        let sizes: Vec<_> = lines
            .iter()
            .map(|l| (l.start, l.end, l.font_size))
            .collect();
        assert_eq!(sizes, [(0, 0, SIZE * 2), (1, 2, SIZE), (3, 3, SIZE * 2)]);
    }

    #[test]
    fn ligature_mark_and_astral_keep_scalar_carets() {
        let lines = layout("ffi x\u{0323}😀", i32::MAX);
        let line = &lines[0];
        let offsets: Vec<_> = line.carets.iter().map(|c| c.offset).collect();
        let clusters: Vec<_> = line.glyphs.iter().map(|g| g.cluster).collect();
        assert_eq!((line.start, line.end), (0, 7));
        assert_eq!(offsets, [0, 1, 2, 3, 4, 6, 7]);
        assert_eq!(clusters, [0, 3, 4, 4, 6]);
        assert_eq!(line.glyphs[3].advance, 0);
        assert_ne!(line.glyphs[3].x, line.carets[5].x);
        assert!(line.carets.windows(2).all(|pair| pair[0].x < pair[1].x));
        assert_eq!(line.carets.last().unwrap().x, line.width);
        assert_eq!(
            line.glyphs.iter().map(|g| g.advance).sum::<i32>(),
            line.width
        );
    }

    #[test]
    fn exact_width_prefers_spaces_and_rebases_to_local_geometry() {
        let exact = layout("one two ", i32::MAX)[0].width;
        let lines = layout("one two three", exact);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            (lines[0].start, lines[0].end, lines[0].width),
            (0, 8, exact)
        );
        assert_eq!((lines[1].start, lines[1].end), (8, 13));
        assert_eq!(lines[1].carets[0], Caret { offset: 8, x: 0 });
        assert_eq!(layout("one two three", exact - 1)[0].end, 4);

        let mut expected = layout("three", i32::MAX).remove(0);
        expected.start += 8;
        expected.end += 8;
        for glyph in &mut expected.glyphs {
            glyph.cluster += 8;
        }
        for caret in &mut expected.carets {
            caret.offset += 8;
        }
        assert_eq!(lines[1], expected);
    }

    #[test]
    fn first_line_indent_fits_at_equality_and_spills_one_unit_below() {
        let two = layout("WW", i32::MAX)[0].width;
        let three = layout("WWW", i32::MAX)[0].width;
        let shaped = shape("WWWWW", FONT, SIZE).unwrap();
        let exact = wrap_widths(
            &shaped,
            Widths {
                first: two,
                rest: three,
            },
        )
        .unwrap();
        assert_eq!(exact.len(), 2);
        assert_eq!((exact[0].start, exact[0].end, exact[0].width), (0, 2, two));
        assert_eq!(
            (exact[1].start, exact[1].end, exact[1].width),
            (2, 5, three)
        );

        for (first, rest, expected_ends) in
            [(two - 1, three, [1, 4, 5]), (two, three - 1, [2, 4, 5])]
        {
            let lines = wrap_widths(&shaped, Widths { first, rest }).unwrap();
            assert_eq!(
                lines.iter().map(|line| line.end).collect::<Vec<_>>(),
                expected_ends
            );
        }
    }

    #[test]
    fn hanging_indent_keeps_rest_width_after_soft_and_hard_breaks() {
        let one = layout("W", i32::MAX)[0].width;
        let two = layout("WW", i32::MAX)[0].width;
        let shaped = shape("WWW\nWW", FONT, SIZE).unwrap();
        let lines = wrap_widths(
            &shaped,
            Widths {
                first: two,
                rest: one,
            },
        )
        .unwrap();
        let spans: Vec<_> = lines.iter().map(|l| (l.start, l.end, l.width)).collect();
        assert_eq!(spans, [(0, 2, two), (2, 3, one), (4, 5, one), (5, 6, one)]);
    }

    #[test]
    fn first_empty_hard_line_consumes_first_width() {
        let one = layout("W", i32::MAX)[0].width;
        let shaped = shape("\nWW", FONT, SIZE).unwrap();
        let lines = wrap_widths(
            &shaped,
            Widths {
                first: i32::MAX,
                rest: one,
            },
        )
        .unwrap();
        let spans: Vec<_> = lines.iter().map(|l| (l.start, l.end, l.width)).collect();
        assert_eq!(spans, [(0, 0, 0), (1, 2, one), (2, 3, one)]);
    }

    #[test]
    fn overlong_word_makes_progress_without_unsafe_splits() {
        let lines = layout("ffiWWW", 1);
        let ranges: Vec<_> = lines.iter().map(|line| (line.start, line.end)).collect();
        assert_eq!(ranges, [(0, 3), (3, 4), (4, 5), (5, 6)]);
        assert_eq!(lines[0].glyphs.len(), 1);
        assert!(lines.iter().all(|line| line.width > 1));
        let kerned = layout("AV", i32::MAX);
        assert!(kerned[0].width < layout("A", i32::MAX)[0].width + layout("V", i32::MAX)[0].width);
        assert_eq!(layout("AV", 1), kerned);
        assert_eq!(layout("W\u{00a0}W", 1).len(), 1);
        assert_eq!(layout("W\u{2011}W", 1), layout("W\u{2011}W", i32::MAX));
    }

    #[test]
    fn empty_hard_lines_still_have_carets() {
        let lines = layout("\né\n\n", i32::MAX);
        let ranges: Vec<_> = lines.iter().map(|line| (line.start, line.end)).collect();
        assert_eq!(ranges, [(0, 0), (1, 2), (3, 3), (4, 4)]);
        for i in [0, 2, 3] {
            let line = &lines[i];
            assert_eq!(line.width, 0);
            assert!(line.glyphs.is_empty());
            assert_eq!(
                line.carets,
                [Caret {
                    offset: line.start,
                    x: 0
                }]
            );
        }
        assert_eq!(layout("", 1), &lines[..1]);
    }

    #[test]
    fn rejects_invalid_or_unsupported_inputs() {
        assert!(shape("", b"", SIZE).unwrap_err().contains("invalid font"));
        assert!(shape("", FONT, 0).unwrap_err().contains("positive"));
        for unsupported in ['א', '\t', '\r', '\u{202e}', '\u{200d}', '\u{fe0f}'] {
            let error = shape(&format!("é{unsupported}"), FONT, SIZE).unwrap_err();
            assert!(error.contains("unsupported text character"));
            assert!(error.contains("scalar offset 1"));
        }
        assert!(
            shape("🙂", FONT, SIZE)
                .unwrap_err()
                .contains("missing font glyph at scalar offset 0")
        );
        assert!(wrap(&shape("A", FONT, SIZE).unwrap(), 0).is_err());
        let empty = shape("", FONT, SIZE).unwrap();
        for (first, rest) in [(0, 1), (1, -1)] {
            assert!(wrap_widths(&empty, Widths { first, rest }).is_err());
        }
        assert!(
            wrap(&shape("W\u{00a0}W", FONT, i32::MAX).unwrap(), 1)
                .unwrap_err()
                .contains("coordinates overflow")
        );
    }

    #[test]
    fn heap_estimate_includes_hard_lines_and_nested_geometry() {
        let empty = shape("", FONT, SIZE).unwrap().heap_bytes();
        assert!(empty > 0);
        assert!(shape("\n\n", FONT, SIZE).unwrap().heap_bytes() > empty);
        assert!(shape("one two three", FONT, SIZE).unwrap().heap_bytes() > empty);
    }
}
#[test]
fn periodic_tabs_round_each_absolute_stop_without_cumulative_drift() {
    let em = 2048;
    assert_eq!(next_periodic_tab(301, 0, em), 963);
    assert_eq!(next_periodic_tab(301, 963 * em - 1, em), 963);
    assert_eq!(next_periodic_tab(301, 963 * em, em), 1926);
    assert_eq!(next_periodic_tab(301, 1926 * em, em), 2890);
    assert_eq!(next_periodic_tab(301, 2890 * em, em), 3853);
}
