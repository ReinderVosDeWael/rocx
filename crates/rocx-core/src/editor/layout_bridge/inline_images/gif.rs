//! Validate the static GIF subset before giving the original bytes to a painter.

use weezl::{BitOrder, LzwStatus, decode::Decoder};

use super::{Check, MAX_IMAGE_BYTES, MAX_IMAGE_DIMENSION};

pub(super) const MAX_GIF_PIXELS: usize = 32 * 1024 * 1024;

pub(super) fn verify(bytes: &[u8], pixels_left: &mut usize) -> Check<()> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("GIF exceeds the image byte limit".into());
    }
    let invalid = "invalid GIF data";
    let (header, rest) = bytes.split_first_chunk::<13>().ok_or(invalid)?;
    if !matches!(&header[..6], b"GIF87a" | b"GIF89a") {
        return Err("expected a GIF87a or GIF89a signature".into());
    }
    let width = u16::from_le_bytes([header[6], header[7]]);
    let height = u16::from_le_bytes([header[8], header[9]]);
    if [width, height]
        .into_iter()
        .any(|n| !(1..=MAX_IMAGE_DIMENSION).contains(&u32::from(n)))
    {
        return Err("GIF dimensions exceed the supported pixel range".into());
    }
    if header[10] & 0x80 == 0 || header[12] != 0 {
        return Err("GIF requires a global palette and default pixel aspect ratio".into());
    }
    let colors = 2usize << (header[10] & 7);
    if usize::from(header[11]) >= colors {
        return Err("invalid GIF background palette index".into());
    }
    let bytes = rest.get(3 * colors..).ok_or(invalid)?;
    if bytes.first() == Some(&0x21) {
        return Err("GIF extensions are unsupported in the static profile".into());
    }
    let (frame, rest) = bytes.split_first_chunk::<11>().ok_or(invalid)?;
    if frame[0] != 0x2c {
        return Err("GIF requires exactly one image frame".into());
    }
    if frame[1..5] != [0; 4] || frame[5..9] != header[6..10] || frame[9] != 0 {
        return Err(
            "GIF requires a full-canvas, non-interlaced frame using the global palette".into(),
        );
    }
    let code_size = frame[10];
    if !(2..=8).contains(&code_size) {
        return Err("invalid GIF LZW code size".into());
    }
    let mut bytes = rest;
    let mut compressed = Vec::new();
    loop {
        let (&size, rest) = bytes.split_first().ok_or(invalid)?;
        bytes = rest;
        if size == 0 {
            break;
        }
        let (block, rest) = bytes.split_at_checked(usize::from(size)).ok_or(invalid)?;
        compressed.extend_from_slice(block);
        bytes = rest;
    }
    match bytes {
        [0x3b] => {}
        [0x2c, ..] => return Err("GIF requires exactly one image frame".into()),
        [0x21, ..] => return Err("GIF extensions are unsupported in the static profile".into()),
        _ => return Err("invalid GIF data: expected a final trailer".into()),
    }
    let pixels = usize::from(width) * usize::from(height);
    *pixels_left = pixels_left
        .checked_sub(pixels)
        .ok_or("embedded GIFs exceed the total pixel budget")?;
    let clear = 1u16 << code_size;
    let initial = compressed.first_chunk::<2>().ok_or(invalid)?;
    if u16::from_le_bytes(*initial) & (2 * clear - 1) != clear {
        return Err("invalid GIF LZW data: expected an initial clear code".into());
    }
    // Leave room for one excess index so malformed streams cannot masquerade
    // as complete frames or decode beyond the declared pixel budget.
    let mut indices = vec![0; pixels + 1];
    let mut decoder = Decoder::new(BitOrder::Lsb, code_size);
    let mut written = 0;
    // Feed bytes individually: the decoder can prefetch across the end code
    // from a larger slice, hiding otherwise trailing compressed bytes.
    for (offset, byte) in compressed.iter().enumerate() {
        let result = decoder.decode_bytes(std::slice::from_ref(byte), &mut indices[written..]);
        written += result.consumed_out;
        if result.status.is_err() || result.consumed_in != 1 || written > pixels {
            break;
        }
        if matches!(result.status, Ok(LzwStatus::Done)) {
            if offset + 1 == compressed.len()
                && written == pixels
                && indices[..written].iter().all(|&i| usize::from(i) < colors)
            {
                return Ok(());
            }
            break;
        }
    }
    Err("invalid GIF LZW data or palette indices".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // One pixel, two colors, clear/index 0/end codes (3 bits each).
    const GIF: &[u8] = b"GIF87a\x01\0\x01\0\x80\0\0\
        \0\0\0\xff\xff\xff\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3b";

    #[test]
    fn verifies_raster_and_budgets() {
        let mut left = 1;
        verify(GIF, &mut left).unwrap();
        assert_eq!(left, 0);
        assert!(verify(GIF, &mut left).unwrap_err().contains("pixel budget"));
        let mut revision_89a = GIF.to_vec();
        revision_89a[4] = b'9';
        verify(&revision_89a, &mut 1).unwrap();
        assert!(
            verify(&vec![0; MAX_IMAGE_BYTES + 1], &mut 1)
                .unwrap_err()
                .contains("byte limit")
        );
        let mut large = GIF.to_vec();
        large[6..8].copy_from_slice(&4097u16.to_le_bytes());
        assert!(verify(&large, &mut 1).unwrap_err().contains("pixel range"));
    }

    #[test]
    fn rejects_incomplete_or_ambiguous_rasters() {
        let mut changed = GIF.to_vec();
        changed[31] = 0x54; // clear, palette index 2 (out of range), end
        assert!(
            verify(&changed, &mut 1)
                .unwrap_err()
                .contains("palette indices")
        );
        changed[31] = 0x04;
        changed[32] = 0;
        assert!(verify(&changed, &mut 1).unwrap_err().contains("LZW data"));
        changed[32] = 0x0a; // clear, two indices, end: one more pixel than declared
        assert!(verify(&changed, &mut 1).unwrap_err().contains("LZW data"));
        changed[31..33].copy_from_slice(&[0x44, 1]);
        changed[30] = 3;
        changed.insert(33, 0); // another byte after the end code inside the data
        assert!(verify(&changed, &mut 1).unwrap_err().contains("LZW data"));
        let mut split = GIF.to_vec();
        split[30] = 1;
        split.insert(32, 1);
        verify(&split, &mut 1).unwrap();
    }

    #[test]
    fn rejects_other_frames_and_trailing_bytes() {
        for (offset, value) in [(20, 1), (24, 2), (28, 0x40), (28, 0x80)] {
            let mut changed = GIF.to_vec();
            changed[offset] = value; // offset, frame width, interlace, local palette
            assert!(
                verify(&changed, &mut 2)
                    .unwrap_err()
                    .contains("full-canvas")
            );
        }
        let mut changed = GIF.to_vec();
        changed.splice(34..34, GIF[19..34].iter().copied());
        assert!(
            verify(&changed, &mut 1)
                .unwrap_err()
                .contains("exactly one image frame")
        );
        changed = GIF.to_vec();
        changed.push(0);
        assert!(
            verify(&changed, &mut 1)
                .unwrap_err()
                .contains("final trailer")
        );
    }
}
