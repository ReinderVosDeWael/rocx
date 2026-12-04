//! Bounded validation for the single-strip little-endian RGB control.
//! Preserve TIFF bytes and produce a separate browser-compatible BMP.

#[derive(Debug, PartialEq, Eq)]
struct RgbStrip<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
}

impl RgbStrip<'_> {
    fn bmp_paint(&self, budget: &mut usize) -> Result<Vec<u8>, &'static str> {
        const HEADER: usize = 54;
        let width = self.width as usize;
        let height = self.height as usize;
        let stride = (width * 3 + 3) & !3;
        let len = HEADER + stride * height;
        if len > super::MAX_IMAGE_BYTES {
            return Err("derived TIFF paint exceeds the image byte limit");
        }
        *budget = budget
            .checked_sub(len)
            .ok_or("derived TIFF paint exceeds the opening byte limit")?;
        let mut out = vec![0; len];
        let mut put = |offset, value: u32| {
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(2, len as u32);
        put(10, HEADER as u32);
        put(14, 40);
        put(18, self.width);
        put(22, self.height);
        put(34, (stride * height) as u32);
        out[..2].copy_from_slice(b"BM");
        out[26] = 1;
        out[28] = 24;
        for (rgb, bgr) in self
            .pixels
            .chunks_exact(width * 3)
            .rev()
            .zip(out[HEADER..].chunks_exact_mut(stride))
        {
            let (source, _) = rgb.as_chunks::<3>();
            let (paint, _) = bgr.as_chunks_mut::<3>();
            for (from, to) in source.iter().zip(paint) {
                *to = [from[2], from[1], from[0]];
            }
        }
        Ok(out)
    }
}

pub(super) fn paint(bytes: &[u8], budget: &mut usize) -> Result<Vec<u8>, &'static str> {
    if bytes.len() > super::MAX_IMAGE_BYTES {
        return Err("TIFF exceeds the image byte limit");
    }
    decode(bytes)?.bmp_paint(budget)
}

fn decode(bytes: &[u8]) -> Result<RgbStrip<'_>, &'static str> {
    const TAGS: [u16; 14] = [
        256, 257, 258, 259, 262, 273, 274, 277, 278, 279, 282, 283, 284, 296,
    ];
    const END: usize = 10 + TAGS.len() * 12 + 4;
    if bytes.get(..8) != Some(b"II\x2a\0\x08\0\0\0") || bytes.len() < END {
        return Err("expected a complete little-endian classic TIFF directory");
    }
    let u16_at = |at| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
    let u32_at = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    if usize::from(u16_at(8)) != TAGS.len() || u32_at(END - 4) != 0 {
        return Err("expected one baseline TIFF directory");
    }
    let mut values = [0_u32; TAGS.len()];
    for (i, (tag, shape)) in TAGS
        .into_iter()
        .zip([
            (4, 1),
            (4, 1),
            (3, 3),
            (3, 1),
            (3, 1),
            (4, 1),
            (3, 1),
            (3, 1),
            (4, 1),
            (4, 1),
            (5, 1),
            (5, 1),
            (3, 1),
            (3, 1),
        ])
        .enumerate()
    {
        let at = 10 + i * 12;
        if (u16_at(at), u16_at(at + 2), u32_at(at + 4)) != (tag, shape.0, shape.1) {
            return Err("unexpected baseline TIFF tag, type or count");
        }
        values[i] = u32_at(at + 8);
    }
    let [
        width,
        height,
        bits,
        compression,
        rgb,
        strip,
        orientation,
        channels,
        rows,
        length,
        xres,
        yres,
        planar,
        unit,
    ] = values;
    if (compression, rgb, orientation, channels, rows, planar, unit) != (1, 2, 1, 3, height, 1, 2) {
        return Err("expected one top-left contiguous uncompressed RGB strip");
    }
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
        return Err("TIFF dimensions outside the guarded range");
    }
    if length != width * height * 3 {
        return Err("TIFF strip byte count differs from its dimensions");
    }
    let offset = |value| usize::try_from(value).map_err(|_| "TIFF offset is too large");
    let (strip, bits, xres, yres) = (offset(strip)?, offset(bits)?, offset(xres)?, offset(yres)?);
    let mut metadata = [(bits, 6), (xres, 8), (yres, 8)];
    metadata.sort_unstable();
    let mut previous_end = END;
    for (offset, size) in metadata {
        let end = offset
            .checked_add(size)
            .ok_or("TIFF metadata range overflow")?;
        if offset < previous_end || end > strip || end > bytes.len() {
            return Err("TIFF metadata ranges overlap or leave the media part");
        }
        previous_end = end;
    }
    if u16_at(bits) != 8 || u16_at(bits + 2) != 8 || u16_at(bits + 4) != 8 {
        return Err("expected eight bits per RGB channel");
    }
    for offset in [xres, yres] {
        if u32_at(offset) == 0 || u32_at(offset + 4) == 0 {
            return Err("expected positive TIFF resolutions");
        }
    }
    let pixels = bytes
        .get(strip..)
        .ok_or("TIFF strip offset is outside the media part")?;
    if pixels.len() != length as usize {
        return Err("TIFF strip is truncated or has trailing bytes");
    }
    Ok(RgbStrip {
        width,
        height,
        pixels,
    })
}

#[test]
fn checks_complete_rgb_strip_and_rejects_bad_offsets_or_unsupported_features() {
    let doc = crate::editor::ImportedDocument::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../rocx-layout/tests/fixtures/physical-inline-tiff.docx"
    )))
    .unwrap();
    let bytes = &doc.package.parts["word/media/image1.tiff"];
    let strip = decode(bytes).unwrap();
    let mut budget = super::MAX_IMAGE_BYTES;
    let derivative = paint(bytes, &mut budget).unwrap();
    assert_eq!(budget, super::MAX_IMAGE_BYTES - derivative.len());
    assert!(paint(bytes, &mut 10).is_err());
    super::bmp::verify(&derivative).unwrap();
    let bmp_doc = crate::editor::ImportedDocument::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../rocx-layout/tests/fixtures/physical-inline-bmp.docx"
    )))
    .unwrap();
    let bmp = &bmp_doc.package.parts["word/media/image1.bmp"];
    assert_eq!(derivative[54..], bmp[54..]);
    assert_eq!(
        (strip.width, strip.height, strip.pixels.len()),
        (17, 16, 816)
    );
    for (x, y, expected) in [
        (0, 0, [24, 96, 180]),
        (16, 0, [224, 104, 48]),
        (0, 15, [40, 144, 72]),
        (16, 15, [144, 48, 112]),
    ] {
        let offset = (y * 17 + x) * 3;
        assert_eq!(strip.pixels[offset..offset + 3], expected);
    }
    for length in 0..bytes.len() {
        assert!(decode(&bytes[..length]).is_err(), "{length}");
    }
    for (index, value) in [
        (0, 4097),
        (2, 10),
        (3, 5),
        (5, u32::MAX),
        (6, 6),
        (8, 8),
        (9, 815),
        (10, 182),
        (11, u32::MAX),
        (12, 2),
    ] {
        let mut bad = bytes.to_vec();
        let at = 10 + index * 12 + 8;
        bad[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        assert!(decode(&bad).is_err(), "{index}");
    }
    let mut extended = bytes.to_vec();
    extended.push(0);
    assert!(decode(&extended).is_err());
}
