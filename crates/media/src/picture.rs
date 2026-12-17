use std::{fmt, io::Cursor};

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, imageops::FilterType};

/// Larger pictures are not opened: a small file can claim to be huge.
const MAX_SIDE: u32 = 8192;
const MAX_MEMORY: u64 = 256 * 1024 * 1024;

/// A decoded picture: blue, green, red and alpha bytes, row by row. GPUI draws
/// them in this order.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl fmt::Debug for Bitmap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Bitmap({}x{})", self.width, self.height)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("cannot decode the picture: {0}")]
pub struct DecodeError(#[from] image::ImageError);

fn open(bytes: &[u8]) -> Result<DynamicImage, DecodeError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(image::ImageError::IoError)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);

    let mut decoder = reader.into_decoder()?;
    // Cameras store how the picture has to be turned.
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// Turns a picture into a PNG file of the same size.
pub fn to_png(bytes: &[u8]) -> Result<Vec<u8>, DecodeError> {
    let mut png = Cursor::new(Vec::new());
    open(bytes)?.write_to(&mut png, ImageFormat::Png)?;
    Ok(png.into_inner())
}

/// Decodes the first frame of a GIF, JPEG, PNG or WebP file. The result is made
/// smaller until it fits into the box, but never larger.
pub fn decode(bytes: &[u8], max_width: u32, max_height: u32) -> Result<Bitmap, DecodeError> {
    let mut picture = open(bytes)?;
    if picture.width() > max_width || picture.height() > max_height {
        picture = picture.resize(max_width.max(1), max_height.max(1), FilterType::Triangle);
    }

    let picture = picture.into_rgba8();
    let (width, height) = picture.dimensions();
    let mut pixels = picture.into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Bitmap {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    fn file(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, Rgba([200, 100, 50, 255]));
        let mut bytes = Cursor::new(Vec::new());
        let image = DynamicImage::ImageRgba8(image);
        if format == ImageFormat::Jpeg {
            image.into_rgb8().write_to(&mut bytes, format).unwrap();
        } else {
            image.write_to(&mut bytes, format).unwrap();
        }
        bytes.into_inner()
    }

    #[test]
    fn decodes_what_discord_sends() {
        for format in [
            ImageFormat::Gif,
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::WebP,
        ] {
            let picture = decode(&file(8, 4, format), 100, 100).unwrap();
            assert_eq!((picture.width, picture.height), (8, 4), "{format:?}");
            let [blue, green, red, alpha] = picture.pixels[..4] else {
                panic!("no pixels");
            };
            let close = |value: u8, expected: u8| value.abs_diff(expected) < 8;
            assert!(
                close(blue, 50) && close(green, 100) && close(red, 200),
                "{format:?}"
            );
            assert_eq!(alpha, 255);
        }
    }

    #[test]
    fn a_bitmap_file_becomes_a_png() {
        let bitmap = file(8, 4, ImageFormat::Bmp);
        let png = to_png(&bitmap).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), ImageFormat::Png);
        assert_eq!(
            decode(&png, 100, 100).unwrap(),
            decode(&bitmap, 100, 100).unwrap()
        );
        assert!(to_png(&bitmap[..60]).is_err());
    }

    #[test]
    fn large_pictures_become_smaller() {
        let picture = decode(&file(800, 200, ImageFormat::Png), 100, 100).unwrap();
        assert_eq!((picture.width, picture.height), (100, 25));
        assert_eq!(picture.pixels.len(), 100 * 25 * 4);
    }

    #[test]
    fn refuses_huge_and_broken_files() {
        assert!(decode(b"not a picture", 10, 10).is_err());
        assert!(decode(b"", 10, 10).is_err());
        let wide = file(MAX_SIDE + 1, 1, ImageFormat::Png);
        assert!(decode(&wide, 10, 10).is_err());
        let mut cut = file(64, 64, ImageFormat::Png);
        cut.truncate(60);
        assert!(decode(&cut, 10, 10).is_err());
    }
}
