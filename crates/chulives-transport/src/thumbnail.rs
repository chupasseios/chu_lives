//! Low-cost JPEG thumbnail generator matching `screen-share/web/src/lib/streamThumbnail.ts`
//! (<= 480px wide, JPEG data URL sent every 15s for the "Assistir" on-demand card).

use std::io::Cursor;

use base64::Engine;
use image::{codecs::jpeg::JpegEncoder, ImageBuffer, Rgba};

pub const THUMBNAIL_MAX_WIDTH: u32 = 480;
pub const THUMBNAIL_INTERVAL_SECS: u64 = 15;

pub fn encode_thumbnail_data_url(rgba: &[u8], width: u32, height: u32) -> Option<String> {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return None;
    }
    let img: ImageBuffer<Rgba<u8>, _> = ImageBuffer::from_raw(
        width,
        height,
        rgba[..(width * height * 4) as usize].to_vec(),
    )?;

    let resized = if width > THUMBNAIL_MAX_WIDTH {
        let target_h = ((height as f64 * THUMBNAIL_MAX_WIDTH as f64) / width as f64)
            .round()
            .max(16.0) as u32;
        image::imageops::resize(
            &img,
            THUMBNAIL_MAX_WIDTH,
            target_h,
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };

    let rgb = image::DynamicImage::ImageRgba8(resized).to_rgb8();
    let mut jpeg_bytes = Vec::with_capacity(16 * 1024);
    let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_bytes), 70);
    enc.encode_image(&rgb).ok()?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);
    Some(format!("data:image/jpeg;base64,{b64}"))
}
