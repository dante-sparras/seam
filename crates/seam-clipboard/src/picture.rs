use std::io::{self, Cursor};

use png::{ColorType, Decoder, Limits, Transformations};

const MOST_PIXELS: usize = 100_000_000;
const HEADER: u32 = 40;

pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

pub fn bitmap_from(file: &[u8]) -> io::Result<Vec<u8>> {
    let mut decoder = Decoder::new_with_limits(
        Cursor::new(file),
        Limits {
            bytes: MOST_PIXELS * 4,
        },
    );
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(io::Error::other)?;
    let (width, height) = reader.info().size();
    let pixels = (width as usize).saturating_mul(height as usize);
    let size = reader.output_buffer_size();
    let Some(size) = size.filter(|_| pixels <= MOST_PIXELS) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut decoded = vec![0; size];
    let frame = reader.next_frame(&mut decoded).map_err(io::Error::other)?;
    decoded.truncate(frame.buffer_size());

    let (columns, rows) = (i32::try_from(width), i32::try_from(height));
    let (Ok(columns), Ok(rows)) = (columns, rows) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut bitmap = Vec::with_capacity(HEADER as usize + pixels * 4);
    bitmap.extend(HEADER.to_le_bytes());
    bitmap.extend(columns.to_le_bytes());
    bitmap.extend(rows.to_le_bytes());
    bitmap.extend(1_u16.to_le_bytes());
    bitmap.extend(32_u16.to_le_bytes());
    bitmap.extend([0; 24]);
    for row in decoded.chunks_exact(frame.line_size).rev() {
        match frame.color_type {
            ColorType::GrayscaleAlpha => {
                for [gray, alpha] in row.as_chunks::<2>().0 {
                    bitmap.extend(on_white([*gray, *gray, *gray], *alpha));
                }
            }
            ColorType::Rgba => {
                for [red, green, blue, alpha] in row.as_chunks::<4>().0 {
                    bitmap.extend(on_white([*blue, *green, *red], *alpha));
                }
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
    Ok(bitmap)
}

fn on_white(color: [u8; 3], alpha: u8) -> [u8; 4] {
    let alpha = u32::from(alpha);
    let [first, second, third] =
        color.map(|part| ((u32::from(part) * alpha + 255 * (255 - alpha)) / 255) as u8);
    [first, second, third, 255]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use png::{BitDepth, Encoder};

    use super::*;

    fn png(color: ColorType, size: (u32, u32), pixels: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = Encoder::new(&mut file, size.0, size.1);
        encoder.set_color(color);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
        writer.finish().unwrap();
        file
    }

    #[test]
    fn the_last_row_comes_first_and_nothing_shows_through() {
        let red_above_nothing = [255, 0, 0, 255, 9, 9, 9, 0];
        let bitmap = bitmap_from(&png(ColorType::Rgba, (1, 2), &red_above_nothing)).unwrap();

        assert_eq!(bitmap[40..], [255, 255, 255, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn every_kind_of_png_becomes_the_same_kind_of_bitmap() {
        let gray = bitmap_from(&png(ColorType::Grayscale, (1, 1), &[7])).unwrap();
        let color = bitmap_from(&png(ColorType::Rgb, (1, 1), &[1, 2, 3])).unwrap();

        assert_eq!(gray[40..], [7, 7, 7, 255]);
        assert_eq!(color[40..], [3, 2, 1, 255]);
    }

    #[test]
    fn broken_and_huge_pictures_are_refused() {
        assert!(bitmap_from(b"\x89PNG\r\n\x1a\nnot a picture").is_err());

        let mut huge = png(ColorType::Rgb, (1, 1), &[1, 2, 3]);
        huge[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
        assert!(bitmap_from(&huge).is_err());
    }
}
