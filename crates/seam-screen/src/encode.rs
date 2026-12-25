use png::{BitDepth, ColorType, Compression, Encoder};

pub fn png_from_bgrx(width: u32, height: u32, bgrx: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    let rgb: Vec<u8> = bgrx
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[blue, green, red, _]| [*red, *green, *blue])
        .collect();
    let mut file = Vec::new();
    let mut encoder = Encoder::new(&mut file, width, height);
    encoder.set_color(ColorType::Rgb);
    encoder.set_depth(BitDepth::Eight);
    encoder.set_compression(Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(file)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn colors_keep_their_places() {
        let blue_then_orange = [255, 0, 0, 0, 0, 128, 255, 0];

        let file = png_from_bgrx(2, 1, &blue_then_orange).unwrap();

        let mut reader = png::Decoder::new(Cursor::new(file)).read_info().unwrap();
        let mut pixels = [0; 6];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(pixels, [0, 0, 255, 255, 128, 0]);
    }
}
