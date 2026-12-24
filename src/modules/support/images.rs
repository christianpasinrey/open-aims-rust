//! Screenshots from people nobody knows: decoded and written again, which drops their metadata (where
//! and with what they were taken) and anything hidden after the image.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use laravel::http::UploadedFile;
use laravel::validation::InvalidInput;
use laravel::{lang, task};
use tokio::sync::Semaphore;

/// A small file can declare a canvas that takes gigabytes once decoded.
const MAX_PIXELS: u64 = 40_000_000;
const JPEG_QUALITY: u8 = 85;

/// A canvas of [`MAX_PIXELS`] takes over a hundred megabytes while it is open.
static DECODING: Semaphore = Semaphore::const_new(2);

pub struct CleanImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub extension: &'static str,
    pub name: String,
}

enum Refused {
    TooLarge,
    Unreadable,
}

pub async fn clean(files: Vec<UploadedFile>) -> laravel::Result<Vec<CleanImage>> {
    let mut images = Vec::with_capacity(files.len());
    for file in files {
        let name = file.client_name().chars().take(200).collect();
        let bytes = file.bytes().await?;
        let _turn = DECODING.acquire().await?;
        let written = task::spawn_blocking(move || written_again(&bytes)).await?;
        images.push(match written {
            Ok((bytes, format)) => {
                let (mime, extension) = match format {
                    ImageFormat::Png => ("image/png", "png"),
                    ImageFormat::WebP => ("image/webp", "webp"),
                    _ => ("image/jpeg", "jpg"),
                };
                CleanImage {
                    bytes,
                    mime,
                    extension,
                    name,
                }
            }
            Err(refused) => {
                let message = match refused {
                    Refused::TooLarge => lang::get!("The screenshot is too large. Send a smaller image."),
                    Refused::Unreadable => lang::get!("The screenshot could not be read. Send it again as png or jpg."),
                };
                return Err(InvalidInput::new().with("screenshots", message).into());
            }
        });
    }
    Ok(images)
}

fn written_again(bytes: &[u8]) -> Result<(Vec<u8>, ImageFormat), Refused> {
    let unreadable = |_| Refused::Unreadable;
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Refused::Unreadable)?;
    let format = reader
        .format()
        .filter(|format| matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP))
        .ok_or(Refused::Unreadable)?;
    let mut decoder = reader.into_decoder().map_err(unreadable)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Refused::TooLarge);
    }
    // The turn of a phone's photo is metadata: applied before it is dropped.
    let orientation = decoder.orientation().map_err(unreadable)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    image.apply_orientation(orientation);

    let mut out = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => image.write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)),
        // The encoder writes these with 8 bits a channel only.
        ImageFormat::WebP => DynamicImage::ImageRgba8(image.into_rgba8()).write_to(&mut out, format),
        _ => image.write_to(&mut out, format),
    }
    .map_err(unreadable)?;
    Ok((out.into_inner(), format))
}
