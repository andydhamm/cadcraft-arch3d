//! A picture kept in the drawing as the PNG or JPEG file it came in.
//!
//! A scanned material is four or five images of 1024 or 2048 pixels: about 80 MB of plain pixels,
//! a few MB as files. The drawing carries the files; whoever draws them decodes them.

use super::ImageRgba;
use craft_image_codecs::{ChannelLayout, DecodeOptions, EncodeOptions, Format, Image, Limits, SampleType};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// Longest side of a stored picture (pixels).
pub const MAX_IMAGE_FILE_SIDE: u32 = 4096;
/// Largest stored picture file (bytes).
pub const MAX_IMAGE_FILE_BYTES: usize = 16 << 20;

/// A PNG or JPEG file with what can be known about it without decoding it. Clones share the bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageFile {
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// Mean of the red, green and blue bytes: what stands in for a picture that is not drawn.
    pub mean: [u8; 3],
    /// Some pixels are more than half transparent.
    pub holes: bool,
    /// Many pixels are partly transparent, as on a sheer curtain and not as on the rim of a leaf.
    pub sheer: bool,
    bytes: Arc<[u8]>,
    /// Tells the file apart from any other ([`stamp_of`]).
    stamp: u64,
}

impl ImageFile {
    /// Check and keep a PNG or JPEG file as it is.
    pub fn new(bytes: &[u8]) -> Result<ImageFile, String> {
        if bytes.len() > MAX_IMAGE_FILE_BYTES {
            return Err(format!("the picture file is larger than {} MiB", MAX_IMAGE_FILE_BYTES >> 20));
        }
        let image = decode(bytes)?;
        Ok(ImageFile {
            size: [image.width, image.height],
            mean: image.mean_srgb(),
            holes: image.rgba.chunks_exact(4).any(|p| p.get(3).is_some_and(|a| *a < 128)),
            sheer: image.rgba.chunks_exact(4).filter(|p| p.get(3).is_some_and(|a| (13..=242).contains(a))).count() > image.rgba.len() / 4 / 20,
            bytes: bytes.into(),
            stamp: stamp_of(bytes),
        })
    }

    /// `image` as a file: a JPEG, or a PNG when it is not opaque.
    pub fn of(image: &ImageRgba) -> Result<ImageFile, String> {
        if !image.is_valid() {
            return Err("the picture is not valid".into());
        }
        let opaque = image.rgba.chunks_exact(4).all(|p| p.get(3) == Some(&255));
        let (format, layout, data) = if opaque {
            let rgb = image.rgba.chunks_exact(4).flat_map(|p| p.iter().take(3).copied()).collect();
            (Format::Jpeg, ChannelLayout::Rgb, rgb)
        } else {
            (Format::Png, ChannelLayout::Rgba, image.rgba.clone())
        };
        let picture = Image::from_raw(image.width, image.height, layout, SampleType::U8, data).map_err(|e| e.to_string())?;
        let options = EncodeOptions { jpeg_quality: 94, jpeg_chroma_subsampling: false, ..Default::default() };
        ImageFile::new(&craft_image_codecs::encode(&picture, format, &options).map_err(|e| e.to_string())?)
    }

    /// The picture halved until neither side is longer than `side`, written again; `None` when it
    /// cannot be read, already fits, or would not take fewer bytes.
    pub fn reduced(&self, side: u32) -> Option<ImageFile> {
        let mut image = self.decode()?;
        while image.width.max(image.height) > side.max(1) {
            image = halved(&image);
        }
        ImageFile::of(&image).ok().filter(|f| f.size != self.size && f.bytes().len() < self.bytes().len())
    }

    /// A number no other file has, for a cache of what is made from this one.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// The file.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// `image/png` or `image/jpeg`.
    pub fn mime(&self) -> &'static str {
        if self.is_jpeg() { "image/jpeg" } else { "image/png" }
    }

    fn is_jpeg(&self) -> bool {
        self.bytes.starts_with(&[0xff, 0xd8])
    }

    /// Whether the size is in range and the file starts like a PNG or a JPEG; [`ImageFile::decode`]
    /// finds out the rest.
    pub fn is_valid(&self) -> bool {
        self.size.iter().all(|s| (1..=MAX_IMAGE_FILE_SIDE).contains(s))
            && self.bytes.len() <= MAX_IMAGE_FILE_BYTES
            && (self.is_jpeg() || self.bytes.starts_with(b"\x89PNG"))
    }

    /// The pixels; `None` when the file is damaged or is not the size it says.
    pub fn decode(&self) -> Option<ImageRgba> {
        decode(&self.bytes).ok().filter(|i| [i.width, i.height] == self.size)
    }
}

/// The pixels of a PNG or JPEG file within the size limits.
fn decode(bytes: &[u8]) -> Result<ImageRgba, String> {
    let format =
        craft_image_codecs::detect(bytes).filter(|f| matches!(f, Format::Png | Format::Jpeg)).ok_or("the picture is not a PNG or JPEG file")?;
    let side = MAX_IMAGE_FILE_SIDE;
    let pixels = u64::from(side) * u64::from(side);
    let limits = Limits::new(side, side, pixels, pixels * 8);
    let image = craft_image_codecs::decode_as_with(format, bytes, &DecodeOptions { limits, keep_orientation: true })
        .map_err(|e| format!("cannot read the picture: {e}"))?;
    let (width, height) = image.dimensions();
    let rgba = ImageRgba::new(width, height, image.to_rgba8());
    if rgba.is_valid() { Ok(rgba) } else { Err("the picture has no pixels".into()) }
}

/// `image` at half its size: the mean of each 2 x 2 block, its colour weighted by alpha.
fn halved(image: &ImageRgba) -> ImageRgba {
    let (w, h) = (image.width as usize, image.height as usize);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut rgba = Vec::with_capacity(nw * nh * 4);
    for i in 0..nw * nh {
        let (x, y) = (i % nw * 2, i / nw * 2);
        let mut sum = [0u32; 4];
        for (x, y) in [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)] {
            let at = (y.min(h - 1) * w + x.min(w - 1)) * 4;
            if let Some([r, g, b, a]) = image.rgba.get(at..at + 4) {
                let a = u32::from(*a);
                sum = [sum[0] + u32::from(*r) * a, sum[1] + u32::from(*g) * a, sum[2] + u32::from(*b) * a, sum[3] + a];
            }
        }
        let alpha = sum[3].max(1);
        rgba.extend(
            [(sum[0] + alpha / 2) / alpha, (sum[1] + alpha / 2) / alpha, (sum[2] + alpha / 2) / alpha, (sum[3] + 2) / 4].map(|v| v.min(255) as u8),
        );
    }
    ImageRgba::new(nw as u32, nh as u32, rgba)
}

fn stamp_of(bytes: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    hash.finish()
}

/// How the drawing writes a file: its bytes as base64 text.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    size: [u32; 2],
    mean: [u8; 3],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    holes: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sheer: bool,
    file: String,
}

impl Serialize for ImageFile {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let file = craft_mime::base64::STANDARD.encode(&self.bytes);
        Stored { size: self.size, mean: self.mean, holes: self.holes, sheer: self.sheer, file, ..Default::default() }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ImageFile {
    /// Text that is not base64 reads as no bytes, which [`ImageFile::is_valid`] refuses.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = Stored::deserialize(deserializer)?;
        let bytes = craft_mime::base64::STANDARD.decode(s.file.as_bytes()).unwrap_or_default();
        let stamp = stamp_of(&bytes);
        Ok(ImageFile { stamp, size: s.size, mean: s.mean, holes: s.holes, sheer: s.sheer, bytes: bytes.into(), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::ArchModel;
    use super::*;

    fn picture(alpha: u8) -> ImageRgba {
        let rgba = (0..32u32 * 32).flat_map(|i| [(i % 32) as u8 * 8, (i / 32) as u8 * 8, 60, if i % 2 == 0 { 255 } else { alpha }]).collect();
        ImageRgba::new(32, 32, rgba)
    }

    #[test]
    fn a_picture_survives_the_drawing_as_its_own_file() {
        for (alpha, mime) in [(255, "image/jpeg"), (0, "image/png")] {
            let file = ImageFile::of(&picture(alpha)).unwrap();
            assert_eq!((file.mime(), file.holes, file.size), (mime, alpha == 0, [32, 32]));
            let mut model = ArchModel::default();
            model.image_files.insert("photo".into(), file.clone());
            let text = serde_json::to_string(&model).unwrap();
            let back: ArchModel = serde_json::from_str(&text).unwrap();
            assert_eq!(back.image_files.get("photo").map(ImageFile::bytes), Some(file.bytes()));
            assert_eq!(back.image_files.get("photo"), Some(&file));
            assert!(file.is_valid() && file.decode().is_some_and(|i| i.is_valid()));
        }
        // A PNG is exact.
        assert_eq!(ImageFile::of(&picture(0)).unwrap().decode(), Some(picture(0)));
        assert!(!serde_json::to_string(&ArchModel::default()).unwrap().contains("image_files"));
    }

    #[test]
    fn a_damaged_file_is_refused_and_never_drawn() {
        assert!(ImageFile::new(b"").is_err() && ImageFile::new(b"GIF89a").is_err() && ImageFile::new(b"\x89PNG\r\n\x1a\n").is_err());
        let good = ImageFile::of(&picture(255)).unwrap();
        for text in [r#"{"size":[2,2],"file":"@@"}"#, r#"{"size":[0,0]}"#, r#"{"size":[9000,9000],"file":"/9j/"}"#] {
            let file: ImageFile = serde_json::from_str(text).unwrap();
            assert!(!file.is_valid(), "{text}");
            assert_eq!(file.decode(), None, "{text}");
        }
        // One that lies about its size.
        let lying = ImageFile { size: [16, 16], ..good };
        assert_eq!(lying.decode(), None);
    }
}
