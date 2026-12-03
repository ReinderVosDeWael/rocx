//! Check the exact byte extent of one uncompressed 24-bit Windows bitmap.

use super::{Check, MAX_IMAGE_BYTES, MAX_IMAGE_DIMENSION};

pub(super) fn verify(bytes: &[u8]) -> Check<()> {
    const HEADER: usize = 54;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("BMP exceeds the image byte limit".into());
    }
    if bytes.len() < HEADER || !bytes.starts_with(b"BM") {
        return Err("expected a BMP file header and BITMAPINFOHEADER".into());
    }
    let word = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
    let dword = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    if dword(6) != 0 || dword(10) != HEADER as u32 || dword(14) != 40 {
        return Err("BMP requires one BITMAPINFOHEADER followed directly by pixels".into());
    }
    if word(26) != 1 || word(28) != 24 || dword(30) != 0 || dword(46) != 0 || dword(50) != 0 {
        return Err("BMP requires uncompressed 24-bit RGB without a color table".into());
    }
    // Signed Windows dimensions: a negative height is a different (top-down)
    // profile. Reading both as u32 rejects it and avoids a signed abs overflow.
    let (width, height) = (dword(18), dword(22));
    if [width, height]
        .into_iter()
        .any(|dimension| !(1..=MAX_IMAGE_DIMENSION).contains(&dimension))
    {
        return Err(
            "BMP requires positive bottom-up dimensions in the supported pixel range".into(),
        );
    }
    // 24-bit rows are padded to a four-byte boundary. The dimension guard
    // bounds every multiplication on u32 before comparing file lengths.
    let stride = (width * 3 + 3) & !3;
    let pixels = stride * height;
    let stored_pixel_bytes = dword(34);
    if (stored_pixel_bytes != 0 && stored_pixel_bytes != pixels)
        || (HEADER as u32 + pixels) as usize != bytes.len()
        || dword(2) as usize != bytes.len()
    {
        return Err("BMP pixel extent must exactly match the padded rows".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_stride_and_rejects_unsupported_header_variants() {
        let mut bytes = [0; 62];
        bytes[..2].copy_from_slice(b"BM");
        let set =
            |b: &mut [u8], at, value: u32| b[at..at + 4].copy_from_slice(&value.to_le_bytes());
        set(&mut bytes, 2, 62);
        set(&mut bytes, 10, 54);
        set(&mut bytes, 14, 40);
        set(&mut bytes, 18, 1);
        set(&mut bytes, 22, 2);
        bytes[26] = 1;
        bytes[28] = 24;
        assert!(verify(&bytes).is_ok());
        for (at, value, error) in [
            (2, 61, "padded rows"),
            (10, 55, "BITMAPINFOHEADER"),
            (14, 108, "BITMAPINFOHEADER"),
            (18, u32::MAX, "positive bottom-up"),
            (22, (-2_i32) as u32, "positive bottom-up"),
            (30, 3, "uncompressed 24-bit"),
            (34, 6, "padded rows"),
            (46, 1, "without a color table"),
        ] {
            let mut changed = bytes;
            set(&mut changed, at, value);
            assert!(verify(&changed).unwrap_err().contains(error));
        }
        assert!(verify(&bytes[..61]).unwrap_err().contains("padded rows"));
    }
}
