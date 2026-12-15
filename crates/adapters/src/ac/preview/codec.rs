use std::io::Cursor;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

const MAX_SIDE: usize = 8192;
const MAX_PIXELS: usize = 16_000_000;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const EDGE: usize = 512;

#[derive(Clone, Copy)]
pub(super) enum Format {
    Png,
    Jpeg,
}

struct Size {
    width: usize,
    height: usize,
}

impl Size {
    fn checked(width: usize, height: usize, pixel_bytes: usize) -> Option<Self> {
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return None;
        }
        let pixels = width * height;
        if pixels > MAX_PIXELS || pixels.checked_mul(pixel_bytes)? > MAX_BYTES {
            return None;
        }
        Some(Self { width, height })
    }

    fn scaled(&self) -> Self {
        let divisor = EDGE.max(self.width).max(self.height);
        Self {
            width: (self.width * EDGE / divisor).max(1),
            height: (self.height * EDGE / divisor).max(1),
        }
    }
}

pub(super) fn thumbnail(bytes: &[u8], format: Format) -> Option<Vec<u8>> {
    let (size, pixels) = match format {
        Format::Png => png_pixels(bytes)?,
        Format::Jpeg => jpeg_pixels(bytes)?,
    };
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, size.width as u32, size.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&pixels).ok()?;
        writer.finish().ok()?;
    }
    (output.len() <= 2 * 1024 * 1024).then_some(output)
}

fn png_size(bytes: &[u8]) -> Option<Size> {
    let header = bytes.get(0..33)?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") || header[28] != 0 {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    let channels = match header[25] {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let depth = if header[24] == 16 { 2 } else { 1 };
    let size = Size::checked(width as usize, height as usize, 4.max(channels * depth))?;
    let mut chunks = &bytes[33..];
    while let Some(chunk) = chunks.get(..12) {
        let length = u32::from_be_bytes(chunk[..4].try_into().ok()?) as usize;
        chunks = chunks.get(length.checked_add(12)?..)?;
        match &chunk[4..8] {
            b"acTL" | b"fcTL" | b"fdAT" | b"IHDR" => return None,
            b"IEND" => return (length == 0 && chunks.is_empty()).then_some(size),
            _ => {}
        }
    }
    None
}

fn png_pixels(bytes: &[u8]) -> Option<(Size, Vec<u8>)> {
    let size = png_size(bytes)?;
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: 4 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let channels = reader.output_color_type().0.samples();
    let target = size.scaled();
    let mut pixels = Vec::with_capacity(target.width * target.height * 4);
    let mut next = 0;
    for y in 0..size.height {
        let row = reader.next_row().ok()??;
        if next < target.height && y == next * size.height / target.height {
            sample(&mut pixels, row.data(), channels, size.width, target.width)?;
            next += 1;
        }
    }
    reader.finish().ok()?;
    Some((target, pixels))
}

fn sample(
    pixels: &mut Vec<u8>,
    row: &[u8],
    channels: usize,
    width: usize,
    target: usize,
) -> Option<()> {
    for x in 0..target {
        let offset = (x * width / target) * channels;
        let rgba = match *row.get(offset..offset + channels)? {
            [gray] => [gray, gray, gray, 255],
            [gray, alpha] => [gray, gray, gray, alpha],
            [r, g, b] => [r, g, b, 255],
            [r, g, b, a] => [r, g, b, a],
            _ => return None,
        };
        pixels.extend_from_slice(&rgba);
    }
    Some(())
}

fn jpeg_size(bytes: &[u8]) -> Option<Size> {
    let mut data = bytes
        .strip_prefix(&[0xff, 0xd8])?
        .strip_suffix(&[0xff, 0xd9])?;
    let mut frame = None;
    for _ in 0..256 {
        let header = data.get(..4)?;
        if header[0] != 0xff {
            return None;
        }
        let length = u16::from_be_bytes([header[2], header[3]]) as usize;
        let segment = data.get(4..2 + length)?;
        data = data.get(2 + length..)?;
        match header[1] {
            0xc0 if frame.is_none() => {
                if segment.len() != 15 || segment[0] != 8 || segment[5] != 3 {
                    return None;
                }
                if !matches!(segment[7], 0x11 | 0x21 | 0x22)
                    || segment[10] != 0x11
                    || segment[13] != 0x11
                {
                    return None;
                }
                let height = u16::from_be_bytes([segment[1], segment[2]]);
                let width = u16::from_be_bytes([segment[3], segment[4]]);
                frame = Some(Size::checked(width.into(), height.into(), 3)?);
            }
            0xda => {
                if segment.len() != 10 || segment[0] != 3 || segment[7..] != [0, 63, 0] {
                    return None;
                }
                if data.is_empty() || data.last() == Some(&0xff) {
                    return None;
                }
                for pair in data.windows(2) {
                    if pair[0] == 0xff && !matches!(pair[1], 0 | 0xd0..=0xd7) {
                        return None;
                    }
                }
                return frame;
            }
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return None,
        }
    }
    None
}

fn jpeg_pixels(bytes: &[u8]) -> Option<(Size, Vec<u8>)> {
    let size = jpeg_size(bytes)?;
    let options = DecoderOptions::default()
        .set_max_width(size.width)
        .set_max_height(size.height)
        .set_strict_mode(true)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let length = size.width * size.height * 3;
    if decoder.output_buffer_size()? != length {
        return None;
    }
    let mut rgb = vec![0; length];
    decoder.decode_into(&mut rgb).ok()?;
    let target = size.scaled();
    let mut pixels = Vec::with_capacity(target.width * target.height * 4);
    for y in 0..target.height {
        let offset = (y * size.height / target.height) * size.width * 3;
        sample(&mut pixels, &rgb[offset..], 3, size.width, target.width)?;
    }
    Some((target, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_and_geometry_are_checked_before_decode() {
        assert!(Size::checked(8192, 1, 4).is_some());
        assert!(Size::checked(8193, 1, 4).is_none());
        assert!(Size::checked(4000, 4001, 3).is_none());
        assert!(Size::checked(4096, 2048, 8).is_some());
        assert!(Size::checked(4096, 2049, 8).is_none());
        assert!(Size::checked(2, 2, usize::MAX).is_none());
    }

    #[test]
    fn rgba16_header_counts_both_bytes_per_channel() {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&4096_u32.to_be_bytes());
        bytes.extend_from_slice(&2048_u32.to_be_bytes());
        bytes.extend_from_slice(&[16, 6, 0, 0, 0]);
        bytes.extend_from_slice(b"\0\0\0\0\0\0\0\0IEND\0\0\0\0");
        assert!(png_size(&bytes).is_some());
        bytes[20..24].copy_from_slice(&2049_u32.to_be_bytes());
        assert!(png_size(&bytes).is_none());
    }

    #[test]
    fn jpeg_frame_limits_precede_decoder_allocation() {
        let mut bytes = Vec::new();
        jpeg_encoder::Encoder::new(&mut bytes, 90)
            .encode(&[0; 768], 16, 16, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        assert!(jpeg_size(&bytes).is_some());
        let frame = bytes.windows(2).position(|p| p == [0xff, 0xc0]).unwrap();
        bytes[frame + 5..frame + 9].copy_from_slice(&[0x10, 0, 0x10, 0]);
        assert!(jpeg_size(&bytes).is_none());
        bytes[frame + 5..frame + 9].copy_from_slice(&[0, 1, 0x20, 1]);
        assert!(jpeg_size(&bytes).is_none());
    }
}
