//! 16-bit greyscale PNG, written by hand: the camera's frames.
//!
//! The pixels are stored, not compressed, in deflate's stored blocks: a frame is twice its pixel
//! count in bytes, and the encoder is short enough to read whole and needs no dependency.

/// A 16-bit greyscale PNG of `pixels`, row by row from the top left.
///
/// # Panics
///
/// If `pixels` isn't `width × height` long.
pub fn gray16(width: u32, height: u32, pixels: &[u16]) -> Vec<u8> {
    let row_length = width as usize;
    assert_eq!(
        pixels.len(),
        row_length * height as usize,
        "the pixels fill the image"
    );
    // Each row starts with its filter, 0: none. Samples are big-endian.
    let mut scanlines = Vec::with_capacity((1 + 2 * row_length) * height as usize);
    for row in pixels.chunks(row_length.max(1)) {
        scanlines.push(0);
        scanlines.extend(row.iter().flat_map(|pixel| pixel.to_be_bytes()));
    }
    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // 16 bits, greyscale, deflate, adaptive filters, not interlaced.
    header.extend([16, 0, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib_stored(&scanlines));
    chunk(&mut png, b"IEND", &[]);
    png
}

/// Appends a chunk: its length, type, data, and the CRC of its type and data.
fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let length = u32::try_from(data.len()).expect("a chunk under 4 GiB");
    png.extend(length.to_be_bytes());
    let start = png.len();
    png.extend(kind);
    png.extend(data);
    let crc = crc32(&png[start..]);
    png.extend(crc.to_be_bytes());
}

/// A zlib stream of `data` in deflate's stored blocks, of at most 65,535 bytes each.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 65_535;
    let mut out = Vec::with_capacity(data.len() + 5 * (data.len() / BLOCK + 1) + 6);
    // Deflate with a 32 KiB window, no dictionary; the check bits make 0x7801 a multiple of 31.
    out.extend([0x78, 0x01]);
    let blocks = data.len().div_ceil(BLOCK).max(1);
    for (n, block) in data
        .chunks(BLOCK)
        .chain(data.is_empty().then_some(&[][..]))
        .enumerate()
    {
        // BFINAL on the last block; BTYPE 00, stored.
        out.push(u8::from(n + 1 == blocks));
        let length = u16::try_from(block.len()).expect("a stored block");
        out.extend(length.to_le_bytes());
        out.extend((!length).to_le_bytes());
        out.extend(block);
    }
    out.extend(adler32(data).to_be_bytes());
    out
}

/// The CRC-32 of PNG and zlib (ISO 3309), a bit at a time.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// zlib's Adler-32 checksum.
pub fn adler32(bytes: &[u8]) -> u32 {
    const MODULUS: u32 = 65_521;
    let (mut a, mut b) = (1u32, 0u32);
    // 5,552 bytes is the most that can be summed before b overflows.
    for block in bytes.chunks(5_552) {
        for &byte in block {
            a += u32::from(byte);
            b += a;
        }
        a %= MODULUS;
        b %= MODULUS;
    }
    (b << 16) | a
}

#[cfg(test)]
pub mod read {
    //! Reads back what [`gray16`](super::gray16) writes, checking every length and checksum, for
    //! the tests.

    use super::{adler32, crc32};

    /// The width, height and pixels of a 16-bit greyscale PNG of stored blocks.
    pub fn gray16(png: &[u8]) -> (u32, u32, Vec<u16>) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "the signature");
        let (mut rest, mut header, mut zlib) = (&png[8..], None, Vec::new());
        loop {
            let length = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
            let (kind, data) = (&rest[4..8], &rest[8..8 + length]);
            let crc = u32::from_be_bytes(rest[8 + length..12 + length].try_into().unwrap());
            assert_eq!(crc, crc32(&rest[4..8 + length]), "the CRC of {kind:?}");
            let end = kind == b"IEND";
            match kind {
                b"IHDR" => header = Some(data.to_vec()),
                b"IDAT" => zlib.extend(data),
                b"IEND" => {}
                _ => panic!("an unexpected chunk {kind:?}"),
            }
            rest = &rest[12 + length..];
            if end {
                break;
            }
        }
        assert!(rest.is_empty(), "nothing after IEND");
        let header = header.expect("IHDR");
        let width = u32::from_be_bytes(header[..4].try_into().unwrap());
        let height = u32::from_be_bytes(header[4..8].try_into().unwrap());
        assert_eq!(header[8..], [16, 0, 0, 0, 0], "16-bit greyscale");

        assert_eq!(zlib[..2], [0x78, 0x01], "the zlib header");
        let (mut at, mut scanlines) = (2, Vec::new());
        loop {
            let last = zlib[at] == 1;
            assert!(zlib[at] <= 1, "a stored block");
            let length = u16::from_le_bytes([zlib[at + 1], zlib[at + 2]]);
            assert_eq!(!length, u16::from_le_bytes([zlib[at + 3], zlib[at + 4]]));
            scanlines.extend(&zlib[at + 5..at + 5 + length as usize]);
            at += 5 + length as usize;
            if last {
                break;
            }
        }
        let adler = u32::from_be_bytes(zlib[at..].try_into().expect("four bytes"));
        assert_eq!(adler, adler32(&scanlines), "the Adler-32");

        let row = 1 + 2 * width as usize;
        assert_eq!(scanlines.len(), row * height as usize);
        let pixels = scanlines
            .chunks(row)
            .flat_map(|line| {
                assert_eq!(line[0], 0, "no filter");
                line[1..]
                    .chunks(2)
                    .map(|sample| u16::from_be_bytes([sample[0], sample[1]]))
                    .collect::<Vec<_>>()
            })
            .collect();
        (width, height, pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksums_give_their_check_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(&[]), 1);
        // Past one summing block, of bytes that would overflow b without the modulus.
        let long = vec![0xFF; 100_000];
        let (a, b) = long.iter().fold((1u64, 0u64), |(a, b), &x| {
            let a = (a + u64::from(x)) % 65_521;
            (a, (b + a) % 65_521)
        });
        assert_eq!(adler32(&long), ((b << 16) | a) as u32);
    }

    #[test]
    fn a_frame_reads_back_as_it_was_written() {
        // 300 × 200 is more than one stored block.
        let pixels: Vec<u16> = (0..300 * 200).map(|i| (i * 37 % 65_536) as u16).collect();
        let png = gray16(300, 200, &pixels);
        assert_eq!(read::gray16(&png), (300, 200, pixels));
    }

    #[test]
    fn a_one_pixel_frame_is_a_png_too() {
        let png = gray16(1, 1, &[0xABCD]);
        assert_eq!(read::gray16(&png), (1, 1, vec![0xABCD]));
    }
}
