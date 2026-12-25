use cadcraft_doc::arch::{ImageFile, ImageRgba, ImageRgbe, between_texels, detail_byte};

const MAX_RADIANCE_DIM: u32 = 8192;
const MAX_HDR_BYTES: usize = 64 * 1024 * 1024;

fn decode_rgbe(pixel: [u8; 4]) -> [f64; 3] {
    let [r, g, b, e] = pixel;
    let factor = if e == 0 { 0.0 } else { 2f64.powi(i32::from(e) - 136) };
    [r as f64 * factor, g as f64 * factor, b as f64 * factor]
}

fn encode_linear_to_rgbe(rgb: [f64; 3]) -> [u8; 4] {
    let max_v = rgb.iter().copied().fold(0.0_f64, f64::max);
    if max_v <= 0.0 {
        return [0, 0, 0, 0];
    }
    // Offset the exponent down by seven so the largest channel lands in
    // 128..=255 (seven mantissa bits); otherwise a downsampled image keeps
    // only one bit per channel.
    let exp = ((max_v.log2() - 7.0).floor() as i32 + 136).clamp(0, 255);
    let scale = 2f64.powi(exp - 136);
    let mant = |v: f64| (v / scale).clamp(0.0, 255.0).round() as u8;
    [mant(rgb[0]), mant(rgb[1]), mant(rgb[2]), exp as u8]
}

fn read_until_blank(bytes: &[u8]) -> Result<usize, String> {
    let len = bytes.len();
    if len < 2 {
        return Err("HDR header is truncated".to_string());
    }
    for i in 0..len.saturating_sub(1) {
        if bytes[i] == b'\n' && bytes[i + 1] == b'\n' {
            return Ok(i + 2);
        }
        if i + 3 < len && bytes[i] == b'\r' && bytes[i + 1] == b'\n' && bytes[i + 2] == b'\r' && bytes[i + 3] == b'\n' {
            return Ok(i + 4);
        }
    }
    Err("HDR header is missing the blank separator".to_string())
}

fn parse_resolution_line(line: &str) -> Result<(u32, u32), String> {
    let tokens: Vec<_> = line.split_whitespace().collect();
    if tokens.len() != 4 || tokens[0] != "-Y" || tokens[2] != "+X" {
        return Err("bad HDR header orientation".to_string());
    }
    let height = tokens[1].parse::<u32>().map_err(|_| "invalid HDR height".to_string())?;
    let width = tokens[3].parse::<u32>().map_err(|_| "invalid HDR width".to_string())?;
    if !(1..=MAX_RADIANCE_DIM).contains(&width) || !(1..=MAX_RADIANCE_DIM).contains(&height) {
        return Err(format!("HDR dimensions {width}x{height} are out of range"));
    }
    Ok((width, height))
}

fn read_resolution_line_after_blank(bytes: &[u8]) -> Result<(usize, (u32, u32)), String> {
    let pos = bytes.iter().position(|&b| b == b'\n').ok_or_else(|| "HDR header is missing the resolution line".to_string())?;
    let line = &bytes[..pos];
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.len() > 64 {
        return Err("HDR resolution line exceeds 64 bytes".to_string());
    }
    if !line.iter().all(u8::is_ascii) {
        return Err("HDR resolution line is not ASCII".to_string());
    }
    let line = std::str::from_utf8(line).map_err(|_| "HDR resolution line is not UTF-8".to_string())?;
    let dims = parse_resolution_line(line)?;
    Ok((pos + 1, dims))
}

fn decode_rle_scanlines(data: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    let expected = width.checked_mul(height).and_then(|n| n.checked_mul(4)).ok_or_else(|| "HDR image is too large".to_string())?;
    // A run packet is two bytes for at most 127 values, so a shorter payload cannot fill the
    // image: refuse it before allocating for the size the header claims.
    if data.len() < height.saturating_mul(4 + 8 * width.div_ceil(127)) {
        return Err(format!("truncated HDR data: too short for {width}x{height}"));
    }
    let mut out = vec![0u8; expected];
    let mut pos = 0usize;
    let mut out_pos = 0usize;

    for _ in 0..height {
        if pos + 4 > data.len() {
            return Err("truncated HDR scanline header".to_string());
        }
        let row_hdr = &data[pos..pos + 4];
        pos += 4;

        let row_width = (u16::from(row_hdr[2]) as usize) << 8 | usize::from(row_hdr[3]);
        if row_hdr[0] != 2 || row_hdr[1] != 2 || row_width != width {
            return Err("bad HDR scanline header".to_string());
        }

        let mut channels = vec![vec![0u8; width]; 4];
        for ch in 0..4 {
            let mut n = 0usize;
            while n < width {
                if pos >= data.len() {
                    return Err("truncated HDR RLE data".to_string());
                }
                let count = data[pos];
                pos += 1;

                if count == 0 {
                    return Err("HDR RLE packet count 0 is invalid".to_string());
                }

                if count <= 128 {
                    // A packet that runs past the scanline is corrupt; clamping it would read the
                    // next packet's header from inside this one's data.
                    let lit_len = count as usize;
                    if lit_len > width - n {
                        return Err("HDR RLE literal run exceeds scanline width".to_string());
                    }
                    if pos + lit_len > data.len() {
                        return Err("truncated HDR RLE literal data".to_string());
                    }
                    for i in 0..lit_len {
                        channels[ch][n + i] = data[pos + i];
                    }
                    pos += lit_len;
                    n += lit_len;
                } else {
                    let run_len = (count - 128) as usize;
                    if run_len > width - n {
                        return Err("HDR RLE run exceeds scanline width".to_string());
                    }
                    if pos >= data.len() {
                        return Err("truncated HDR RLE repeat value".to_string());
                    }
                    let value = data[pos];
                    pos += 1;
                    for i in 0..run_len {
                        channels[ch][n + i] = value;
                    }
                    n += run_len;
                }
            }
        }

        for x in 0..width {
            let i = out_pos + x * 4;
            out[i] = channels[0][x];
            out[i + 1] = channels[1][x];
            out[i + 2] = channels[2][x];
            out[i + 3] = channels[3][x];
        }
        out_pos += width * 4;
    }

    if pos != data.len() {
        return Err("trailing HDR data".to_string());
    }
    Ok(out)
}

/// Parse a Radiance `.hdr` buffer into a raw RGBE image.
pub fn read_hdr(bytes: &[u8]) -> Result<ImageRgbe, String> {
    if bytes.is_empty() {
        return Err("HDR input is empty".to_string());
    }
    if bytes.len() > MAX_HDR_BYTES {
        return Err(format!("HDR input exceeds {MAX_HDR_BYTES} bytes"));
    }
    if !bytes.starts_with(b"#?RADIANCE") && !bytes.starts_with(b"#?RGBE") {
        return Err("bad HDR magic".to_string());
    }
    let header_end = read_until_blank(bytes)?;
    let header = std::str::from_utf8(&bytes[..header_end]).map_err(|_| "HDR header is not UTF-8".to_string())?;
    let format_line = header.lines().find(|line| line.starts_with("FORMAT="));
    if format_line != Some("FORMAT=32-bit_rle_rgbe") {
        return Err("FORMAT=32-bit_rle_rgbe required".to_string());
    }

    let (payload_start, (width, height)) =
        read_resolution_line_after_blank(&bytes[header_end..]).map(|(consumed, dims)| (header_end + consumed, dims))?;
    let payload = &bytes[payload_start..];
    let expected = width as usize * height as usize * 4;
    // The scanline header decides before the length does: a truncated RLE file can happen to be
    // exactly as long as a flat one, and would then decode as noise.
    let [hi, lo] = u16::try_from(width).map_err(|_| "HDR image is too wide".to_string())?.to_be_bytes();
    let rgbe = if payload.starts_with(&[2, 2, hi, lo]) {
        decode_rle_scanlines(payload, width as usize, height as usize)?
    } else if payload.len() == expected {
        payload.to_vec()
    } else if payload.len() >= 4 && payload.starts_with(&[2, 2]) {
        decode_rle_scanlines(payload, width as usize, height as usize)?
    } else {
        return Err(format!("HDR payload length {} does not match {expected} bytes", payload.len()));
    };
    Ok(ImageRgbe { width, height, rgbe, ..Default::default() })
}

/// Downsample an RGBE image while preserving aspect ratio and linear-light averaging.
pub fn fit(img: &ImageRgbe, max_w: u32, max_h: u32) -> ImageRgbe {
    if img.width == 0 || img.height == 0 || max_w == 0 || max_h == 0 {
        return ImageRgbe::default();
    }
    let max_w = max_w.max(1);
    let max_h = max_h.max(1);
    if img.width <= max_w && img.height <= max_h {
        return img.clone();
    }
    let scale = (max_w as f64 / img.width as f64).min(max_h as f64 / img.height as f64);
    let target_w = (img.width as f64 * scale).round().max(1.0) as u32;
    let target_h = (img.height as f64 * scale).round().max(1.0) as u32;
    let scale_x = img.width as f64 / target_w as f64;
    let scale_y = img.height as f64 / target_h as f64;
    let mut out = Vec::with_capacity((target_w as usize) * (target_h as usize) * 4);
    for y in 0..target_h {
        for x in 0..target_w {
            let x0 = ((x as f64) * scale_x).floor() as u32;
            let x1 = (((x + 1) as f64) * scale_x).ceil() as u32;
            let y0 = ((y as f64) * scale_y).floor() as u32;
            let y1 = (((y + 1) as f64) * scale_y).ceil() as u32;
            let mut sum = [0.0_f64; 3];
            let mut count = 0u32;
            for yy in y0..y1.min(img.height) {
                for xx in x0..x1.min(img.width) {
                    let rgb = img.pixel_rgb(xx, yy);
                    sum[0] += rgb[0];
                    sum[1] += rgb[1];
                    sum[2] += rgb[2];
                    count += 1;
                }
            }
            let avg = if count == 0 { [0.0; 3] } else { [sum[0] / count as f64, sum[1] / count as f64, sum[2] / count as f64] };
            let px = encode_linear_to_rgbe(avg);
            out.extend_from_slice(&px);
        }
    }
    ImageRgbe { width: target_w, height: target_h, rgbe: out, ..Default::default() }
}

/// The bundled library sky is read at 8000 cd/m² a unit, whatever else is known of it.
pub const ITEM_NITS: [(&str, f64); 1] = [("polyhaven:kloofendal-puresky", 8000.0)];

/// The luminance given to the middle of a sky whose values are relative (cd/m²): a clear day, as the
/// bundled sky has it.
pub const DAY_SKY: f64 = 2760.0;

/// A sky whose middle is at least this bright holds cd/m²: relative values are about 1.
const CALIBRATED_FROM: f64 = 50.0;

/// A map with no more colours than this is a chart of flat patches and not a picture of a sky.
const CHART_COLOURS: usize = 64;

/// What the values of an HDR image stand for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// cd/m² of a value of 1.
    pub nits: f64,
    /// The median luminance of the image's upper half, in its own values.
    pub middle: f64,
    /// `given` (the user said how bright it is), `relative` (its middle is taken as a clear day's),
    /// `calibrated` or `chart` (both read as cd/m²).
    pub values: &'static str,
}

/// How the values of `img`, the HDR image `id`, are read. A `.hdr` file does not say what a value of
/// 1 is, and almost all are scaled so that the sky is about 1.
pub fn reading(id: &str, img: &ImageRgbe) -> Reading {
    let half = (img.rgbe.len() / 8 * 4).max(4).min(img.rgbe.len());
    let sky = img.rgbe.get(..half).unwrap_or_default();
    let mut light: Vec<f64> = sky
        .chunks_exact(4)
        .map(|p| {
            let [r, g, b] = decode_rgbe([p[0], p[1], p[2], p[3]]);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        })
        .collect();
    let at = light.len() / 2;
    let middle = if light.is_empty() { 0.0 } else { *light.select_nth_unstable_by(at, f64::total_cmp).1 };
    let read = |nits, values| Reading { nits, middle, values };
    if let Some(nits) = img.nits.filter(|n| n.is_finite() && *n > 0.0) {
        return read(nits, "given");
    }
    if let Some((_, nits)) = ITEM_NITS.iter().find(|(item, _)| *item == id) {
        return read(*nits, "relative");
    }
    let mut colours = std::collections::HashSet::new();
    let picture = sky.chunks_exact(4).any(|p| colours.insert(p) && colours.len() > CHART_COLOURS);
    if !picture || middle <= 0.0 {
        read(1.0, "chart")
    } else if middle >= CALIBRATED_FROM {
        read(1.0, "calibrated")
    } else {
        read(DAY_SKY / middle, "relative")
    }
}

/// The largest HDR image that lights a scene and is stored whole.
const LIGHT_SIZE: [u32; 2] = [1024, 512];
/// The largest detail picture kept of a finer one.
const DETAIL_SIZE: [u32; 2] = [4096, 2048];

/// `img` as a drawing holds it: small enough to light with, and the detail of a finer source as an
/// ordinary picture ([`cadcraft_doc::arch::sky_detail_key`]), halved until it can be stored.
pub fn stored(img: &ImageRgbe) -> (ImageRgbe, Option<ImageFile>) {
    let light = fit(img, LIGHT_SIZE[0], LIGHT_SIZE[1]);
    if light.width == img.width && light.height == img.height {
        return (light, None);
    }
    let mut size = DETAIL_SIZE;
    while size[0] > light.width {
        let picture = detail(&fit(img, size[0], size[1]), &light);
        if let Ok(file) = ImageFile::of(&picture) {
            return (light, Some(file));
        }
        size = size.map(|s| s / 2);
    }
    (light, None)
}

/// How much brighter or darker each pixel of `fine` is than `light` seen smoothly.
fn detail(fine: &ImageRgbe, light: &ImageRgbe) -> ImageRgba {
    let small: Vec<[f32; 3]> = light.to_rgb().iter().map(|c| c.map(|v| v as f32)).collect();
    let columns: Vec<_> = (0..fine.width).map(|x| between_texels((x as f32 + 0.5) / fine.width as f32, light.width, true)).collect();
    let mut rgba = Vec::with_capacity(fine.rgbe.len());
    for y in 0..fine.height {
        let (y0, y1, ty) = between_texels((y as f32 + 0.5) / fine.height as f32, light.height, false);
        for (x, &(x0, x1, tx)) in (0..).zip(&columns) {
            let at = |x: usize, y: usize| small.get(y * light.width as usize + x).copied().unwrap_or_default();
            let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
            let full = fine.pixel_rgb(x, y);
            for (k, full) in full.into_iter().enumerate() {
                let mix = |a: [f32; 3], b: [f32; 3]| a[k] + (b[k] - a[k]) * tx;
                let smooth = mix(a, b) + (mix(c, d) - mix(a, b)) * ty;
                rgba.push(if smooth > 0.0 { detail_byte(full as f32 / smooth) } else { 128 });
            }
            rgba.push(255);
        }
    }
    ImageRgba::new(fine.width, fine.height, rgba)
}

/// A filmic tone curve (the Narkowicz fit to the ACES reference transform): maps scene-linear
/// values to display-linear [0, 1], with 0.18 landing near 0.27 and highlights rolling off.
fn aces_filmic(t: f64) -> f64 {
    let t = t.max(0.0);
    ((t * (2.51 * t + 0.03)) / (t * (2.43 * t + 0.59) + 0.14)).clamp(0.0, 1.0)
}

/// The sRGB gamma (OETF) used for the sRGB-encoded display image.
fn srgb_encode(t: f64) -> f64 {
    let t = t.max(0.0).min(1.0);
    if t < 0.0031308 { 12.92 * t } else { 1.055 * t.powf(1.0 / 2.4) - 0.055 }
}

/// Create a thumbnail from an HDR image. The log-average luminance of the non-black
/// pixels is exposed to middle grey (0.18), a filmic tone curve is applied, and the result
/// is sRGB-encoded, so the whole image reads as a picture rather than a single
/// flat colour when a bright sun dominates one pixel.
pub fn display_image(img: &ImageRgbe, max_side: u32) -> ImageRgba {
    let max_side = max_side.max(1);
    let scaled = fit(img, max_side, max_side);
    let mut rgba = Vec::with_capacity((scaled.width as usize) * (scaled.height as usize) * 4);

    // Log-average (geometric) luminance over the non-black pixels. This is the
    // scene luminance that should appear as middle grey in the display image.
    let mut log_sum = 0.0_f64;
    let mut non_black = 0usize;
    for px in scaled.rgbe.chunks_exact(4) {
        let linear = decode_rgbe([px[0], px[1], px[2], px[3]]);
        let lum = (0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]).max(0.0);
        if lum > 1e-12 {
            log_sum += lum.ln();
            non_black += 1;
        }
    }
    let exposure = if non_black == 0 {
        1.0
    } else {
        let mean = (log_sum / non_black as f64).exp().max(1e-30);
        (0.18 / mean).clamp(1e-12, 1e6)
    };

    for px in scaled.rgbe.chunks_exact(4) {
        let linear = decode_rgbe([px[0], px[1], px[2], px[3]]);
        let mut out = [0u8; 3];
        for c in 0..3 {
            let t = (linear[c] * exposure).max(0.0);
            out[c] = (srgb_encode(aces_filmic(t)) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        rgba.extend_from_slice(&[out[0], out[1], out[2], 255]);
    }
    ImageRgba { width: scaled.width, height: scaled.height, rgba, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_hdr(width: u32, height: u32, value: u8) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        data.extend_from_slice(format!("-Y {height} +X {width}\n").as_bytes());
        for _ in 0..height as usize {
            for _ in 0..width as usize {
                data.extend_from_slice(&[value, value, value, 128]);
            }
        }
        data
    }

    fn make_rle_hdr(width: u32, height: u32, value: u8, exp: u8) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        data.extend_from_slice(format!("-Y {height} +X {width}\n").as_bytes());
        for _ in 0..height as usize {
            data.push(2);
            data.push(2);
            data.push((width >> 8) as u8);
            data.push((width & 0xff) as u8);
            for _ in 0..width as usize {
                data.push(1);
                data.push(value);
                data.push(1);
                data.push(value);
                data.push(1);
                data.push(value);
                data.push(1);
                data.push(exp);
            }
        }
        data
    }

    #[test]
    fn polyhaven_hdr_sample_decodes() {
        let path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/library/sample/hdri/kloofendal_48d_partly_cloudy_puresky_1k.hdr");
        let bytes = std::fs::read(path).expect("sample HDR should exist in the repo");
        let img = read_hdr(&bytes).expect("Poly Haven HDR sample should decode");
        assert_eq!(img.width, 1024);
        assert_eq!(img.height, 512);
        assert_eq!(img.rgbe.len(), 1024 * 512 * 4);
    }

    #[test]
    fn resolution_line_with_crlf() {
        let mut hdr = Vec::from(b"#?RADIANCE\r\nFORMAT=32-bit_rle_rgbe\r\n\r\n");
        hdr.extend_from_slice(b"-Y 2 +X 3\r\n");
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        let img = read_hdr(&hdr).unwrap();
        assert_eq!(img.width, 3);
        assert_eq!(img.height, 2);
    }

    #[test]
    fn resolution_line_too_long() {
        let mut hdr = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        hdr.extend_from_slice(b"-Y 2 +X 3 ");
        for _ in 0..60 {
            hdr.push(b' ');
        }
        hdr.push(b'\n');
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        assert!(read_hdr(&hdr).is_err());
    }

    #[test]
    fn resolution_line_non_ascii() {
        let mut hdr = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        hdr.extend_from_slice(b"-Y 2 +X \xc3\xa9\n");
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        assert!(read_hdr(&hdr).is_err());
    }

    #[test]
    fn resolution_line_wrong_orientation() {
        let mut hdr = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        hdr.extend_from_slice(b"+Y 2 -X 3\n");
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        assert!(read_hdr(&hdr).is_err());
    }

    #[test]
    fn resolution_line_missing_numbers() {
        let mut hdr = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        hdr.extend_from_slice(b"-Y +X 3\n");
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        assert!(read_hdr(&hdr).is_err());
    }

    #[test]
    fn resolution_line_extra_whitespace() {
        let mut hdr = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        hdr.extend_from_slice(b"  -Y   2   +X   3  \n");
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        let img = read_hdr(&hdr).unwrap();
        assert_eq!(img.width, 3);
        assert_eq!(img.height, 2);
    }

    #[test]
    fn flat_and_rle_scanlines() {
        let flat = make_hdr(1, 1, 55);
        let flat_img = read_hdr(&flat).unwrap();
        let rle = make_rle_hdr(1, 1, 55, 128);
        let rle_img = read_hdr(&rle).unwrap();
        assert_eq!(flat_img.width, rle_img.width);
        assert_eq!(flat_img.height, rle_img.height);
        assert_eq!(flat_img.rgbe, rle_img.rgbe);
    }

    #[test]
    fn resolution_line_follows_the_blank_line() {
        let mut hdr = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n".as_slice());
        hdr.extend_from_slice(b"-Y 2 +X 3\n");
        hdr.extend_from_slice(&[0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128]);
        let img = read_hdr(&hdr).unwrap();
        assert_eq!(img.width, 3);
        assert_eq!(img.height, 2);
    }

    #[test]
    fn standard_layout_flat_and_rle_decode_alike() {
        let flat = make_hdr(1, 1, 55);
        let flat_img = read_hdr(&flat).unwrap();
        let rle = make_rle_hdr(1, 1, 55, 128);
        let rle_img = read_hdr(&rle).unwrap();
        assert_eq!(flat_img.width, rle_img.width);
        assert_eq!(flat_img.height, rle_img.height);
        assert_eq!(flat_img.rgbe, rle_img.rgbe);
    }

    #[test]
    fn resolution_line_orientation_and_garbage_refused() {
        let mut bad = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n".as_slice());
        bad.extend_from_slice(b"-Y 2 +X 2\n");
        for _ in 0..5 {
            bad.push(2);
            bad.push(2);
            bad.push(0);
            bad.push(2);
            bad.push(1);
            bad.push(1);
            bad.push(1);
            bad.push(128);
        }
        assert!(read_hdr(&bad).is_err());
        let over = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 2\n".to_vec();
        assert!(read_hdr(&over).is_err());
        let trailing = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n\x00\x00\x00\x00\x00".to_vec();
        assert!(read_hdr(&trailing).is_err());
        let bad_orient = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n+Y 2 -X 2\n".to_vec();
        assert!(read_hdr(&bad_orient).is_err());
        let huge = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 9000 +X 9000\n".to_vec();
        assert!(read_hdr(&huge).is_err());
        let missing_nums = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y +X 2\n".to_vec();
        assert!(read_hdr(&missing_nums).is_err());
    }

    #[test]
    fn refuses_truncated_overrun_trailing_bad_header_orientation_huge() {
        let mut bad = Vec::from(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n".as_slice());
        bad.extend_from_slice(b"-Y 2 +X 2\n");
        let mut short = bad.clone();
        short.extend_from_slice(&[2, 2, 0, 2, 1, 1, 1]);
        assert!(read_hdr(&short).is_err());
        let mut overrun = bad.clone();
        overrun.extend_from_slice(&[2, 2, 0, 2, 1, 1, 1, 128, 2, 2, 0, 2, 1, 1, 1, 128, 2, 2, 0, 2, 1, 1, 1, 128, 2, 2, 0, 2, 1, 1, 1, 128]);
        assert!(read_hdr(&overrun).is_err());
        let trailing = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n\x00\x00\x00\x00\x00".to_vec();
        assert!(read_hdr(&trailing).is_err());
        let bad_orient = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n+Y 2 -X 2\n".to_vec();
        assert!(read_hdr(&bad_orient).is_err());
        let huge = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 9000 +X 9000\n".to_vec();
        assert!(read_hdr(&huge).is_err());
    }

    #[test]
    fn fit_downsamples_to_1024_by_512() {
        let mut rgbe = vec![0u8; 2048 * 1024 * 4];
        for px in rgbe.chunks_exact_mut(4) {
            px[3] = 128;
        }
        let img = ImageRgbe { width: 2048, height: 1024, rgbe, ..Default::default() };
        let fit_img = fit(&img, 1024, 512);
        assert_eq!(fit_img.width, 1024);
        assert_eq!(fit_img.height, 512);
    }

    #[test]
    fn rgbe_one_is_one() {
        let pix = decode_rgbe([1, 1, 1, 136]);
        assert!((pix[0] - 1.0).abs() < 1e-9);
        assert!((pix[1] - 1.0).abs() < 1e-9);
        assert!((pix[2] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn display_image_bounded_and_not_uniform() {
        let img = ImageRgbe {
            width: 4,
            height: 2,
            rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128, 255, 0, 0, 128, 0, 255, 0, 128, 0, 0, 255, 128, 0, 0, 0, 128, 0, 0, 0, 128, 0, 0, 0, 128],
            ..Default::default()
        };
        let thumb = display_image(&img, 16);
        assert!(thumb.width <= 16);
        assert!(thumb.height <= 16);
        assert!(thumb.rgba.chunks_exact(4).all(|px| px[3] == 255));
        let rgb = thumb.rgba.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect::<Vec<_>>();
        assert!(rgb.iter().any(|px| px[0] != rgb[0][0] || px[1] != rgb[0][1] || px[2] != rgb[0][2]));
    }

    #[test]
    fn display_image_of_a_sky_with_a_sun_is_not_flat() {
        let width = 32;
        let height = 16;
        let mut rgbe = Vec::new();
        for y in 0..height {
            let t = y as f64 / height as f64;
            for x in 0..width {
                let x_t = x as f64 / (width - 1) as f64;
                let lum = if x == width / 2 && y == height / 2 { 30.0 } else { (0.3 + t * 1.5) * 1.5 * (0.8 + 0.4 * x_t) };
                rgbe.extend_from_slice(&encode_linear_to_rgbe([lum * 0.4, lum * 0.5, lum * 0.8]));
            }
        }
        let img = ImageRgbe { width, height, rgbe, ..Default::default() };
        let thumb = display_image(&img, 64);
        let pixels: Vec<[u8; 3]> = thumb.rgba.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        let colors: std::collections::HashSet<_> = pixels.iter().clone().collect();
        assert!(colors.len() > 30, "sky with sun has only {} distinct colours", colors.len());
    }

    #[test]
    fn display_image_of_the_sample_hdri_is_a_picture() {
        let path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/library/sample/hdri/kloofendal_48d_partly_cloudy_puresky_1k.hdr");
        let bytes = std::fs::read(path).expect("sample HDR should exist");
        let img = read_hdr(&bytes).expect("sample HDR should decode");
        let thumb = display_image(&img, 256);
        let pixels: Vec<[u8; 3]> = thumb.rgba.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        let colors: std::collections::HashSet<_> = pixels.iter().clone().collect();
        assert!(colors.len() > 30, "sample HDRI has only {} distinct colours", colors.len());
    }

    #[test]
    fn display_image_of_the_sample_hdri_is_not_washed_out() {
        let path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/library/sample/hdri/kloofendal_48d_partly_cloudy_puresky_1k.hdr");
        let img = read_hdr(&std::fs::read(path).expect("sample HDR should exist")).expect("sample HDR should decode");
        let thumb = display_image(&img, 256);
        let n = (thumb.width * thumb.height) as f64;
        let white = thumb.rgba.chunks_exact(4).filter(|px| px[0] >= 250 && px[1] >= 250 && px[2] >= 250).count() as f64;
        let mean = thumb.rgba.chunks_exact(4).map(|px| (px[0] as f64 + px[1] as f64 + px[2] as f64) / 3.0).sum::<f64>() / n;
        assert!(white / n < 0.05, "{:.0} % of the sky picture is white", 100.0 * white / n);
        assert!((70.0..=180.0).contains(&mean), "mean level {mean:.0} is not a mid-toned picture");
    }

    #[test]
    fn display_image_shows_middle_grey_as_middle_grey() {
        // A uniform image is its own log average: it must come out mid-toned, not white.
        let rgbe: Vec<u8> = (0..64).flat_map(|_| encode_linear_to_rgbe([3.0, 3.0, 3.0])).collect();
        let thumb = display_image(&ImageRgbe { width: 8, height: 8, rgbe, ..Default::default() }, 8);
        assert!((90..=150).contains(&thumb.rgba[0]), "uniform image shown at level {}", thumb.rgba[0]);
    }

    #[test]
    fn rgbe_encode_keeps_seven_bits_of_the_largest_channel() {
        for base in [0.3, 0.5, 1.0, 1.6, 3.0, 6.0, 13.0] {
            let enc = encode_linear_to_rgbe([base, base * 0.6, base * 0.25]);
            let largest = [enc[0], enc[1], enc[2]].iter().copied().max().unwrap();
            assert!(largest >= 128, "largest channel {largest} for base {base} out of band");
        }
    }

    #[test]
    fn hostile_hdr_does_not_panic() {
        let bad = [0u8; 256];
        let res = std::panic::catch_unwind(|| read_hdr(&bad));
        assert!(res.is_ok());
        assert!(read_hdr(&bad).is_err());
    }

    #[test]
    fn hostile_hdr_is_an_error_never_a_panic_or_a_giant_allocation() {
        let good = make_rle_hdr(16, 8, 100, 128);
        assert!(read_hdr(&good).is_ok());
        for len in 0..good.len() {
            assert!(read_hdr(&good[..len]).is_err(), "truncated at {len}");
        }
        let with = |magic: &str, res: &str, payload: &[u8]| {
            let mut d = format!("{magic}\nFORMAT=32-bit_rle_rgbe\n\n{res}\n").into_bytes();
            d.extend_from_slice(payload);
            read_hdr(&d)
        };
        // A few bytes claiming the largest legal image are refused before the 256 MiB buffer.
        let err = with("#?RADIANCE", "-Y 8192 +X 8192", &[2, 2, 32, 0]).unwrap_err();
        assert!(err.contains("too short for 8192x8192"), "{err}");
        for res in ["-Y 4294967295 +X 4294967295", "-Y 99999999999 +X 4", "-Y 0 +X 4", "-Y -4 +X 4", "-Y NaN +X 4", "-Y 4 +X inf"] {
            assert!(with("#?RADIANCE", res, &[0; 64]).is_err(), "{res}");
        }
        for magic in ["", "P6", "#?JUNK", "#?radiance"] {
            assert!(with(magic, "-Y 1 +X 1", &[1, 1, 1, 128]).is_err(), "{magic}");
        }
        // RGBE has no NaN or infinity: a NaN header value is ignored and the largest texel stays finite.
        let img = read_hdr(b"#?RADIANCE\nEXPOSURE=nan\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n\xff\xff\xff\xff").unwrap();
        assert!(img.pixel_rgb(0, 0).iter().all(|v| v.is_finite()));
    }

    #[test]
    fn hdr_images_pruned_and_capped() {
        let mut model = cadcraft_doc::ArchModel::default();
        model.hdr_images.insert("b".into(), ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() });
        model.hdr_images.insert("a".into(), ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() });
        model.hdr_images.insert("c".into(), ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() });
        model.hdr_images.insert("d".into(), ImageRgbe { width: 2, height: 1, rgbe: vec![0, 0, 0, 128, 0, 0, 0, 128], ..Default::default() });
        model.hdr_images.insert("e".into(), ImageRgbe { width: 1, height: 1, rgbe: vec![0, 0, 0, 0], ..Default::default() });
        model.backdrop = Some(cadcraft_doc::arch::Backdrop::Hdri { image: "b".to_string(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        model.prune_hdr_images();
        assert!(model.hdr_images.contains_key("b"));
        assert!(!model.hdr_images.contains_key("e"));
        assert!(model.hdr_images.len() <= cadcraft_doc::arch::MAX_HDR_IMAGES);
    }

    #[test]
    fn display_image_of_all_black_image() {
        let img = ImageRgbe { width: 4, height: 4, rgbe: vec![0u8; 4 * 4 * 4], ..Default::default() };
        let thumb = display_image(&img, 16);
        assert!(thumb.width <= 16);
        assert!(thumb.height <= 16);
        for px in thumb.rgba.chunks_exact(4) {
            assert!(px[0] < 10 && px[1] < 10 && px[2] < 10, "black pixel should stay dark: {:?}", px);
        }
    }

    #[test]
    fn fit_preserves_aspect_ratio() {
        let img = ImageRgbe { width: 100, height: 50, rgbe: vec![0u8; 100 * 50 * 4], ..Default::default() };
        let fit_img = fit(&img, 40, 20);
        assert_eq!(fit_img.width, 40);
        assert_eq!(fit_img.height, 20);
        let fit_img2 = fit(&img, 20, 100);
        assert_eq!(fit_img2.width, 20);
        assert_eq!(fit_img2.height, 10);
    }

    #[test]
    fn fit_zero_dimensions_returns_empty() {
        let img = ImageRgbe::default();
        let fit_img = fit(&img, 100, 100);
        assert_eq!(fit_img.width, 0);
        assert_eq!(fit_img.height, 0);
        assert!(fit_img.rgbe.is_empty());
    }

    /// A one-row, width-3 RLE file whose first channel is the given packet bytes and whose other
    /// three channels are a valid 3-byte literal each.
    fn rle_row_with_first_channel(first: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 3\n");
        data.extend_from_slice(&[2, 2, 0, 3]);
        data.extend_from_slice(first);
        for _ in 0..3 {
            data.extend_from_slice(&[3, 1, 2, 3]);
        }
        data
    }

    #[test]
    fn rle_packets_longer_than_the_scanline_are_refused() {
        // A literal of 4 in a 3-wide row, and a run of 4.
        assert!(read_hdr(&rle_row_with_first_channel(&[4, 1, 2, 3, 4])).is_err(), "over-long literal");
        assert!(read_hdr(&rle_row_with_first_channel(&[128 + 4, 9])).is_err(), "over-long run");
        // The same rows with packets that fit decode.
        assert!(read_hdr(&rle_row_with_first_channel(&[3, 1, 2, 3])).is_ok());
        assert!(read_hdr(&rle_row_with_first_channel(&[128 + 3, 9])).is_ok());
    }

    #[test]
    fn rle_literal_run_decodes() {
        let mut data = Vec::new();
        data.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        data.extend_from_slice(b"-Y 1 +X 3\n");
        data.push(2);
        data.push(2);
        data.push(0);
        data.push(3);
        data.push(3);
        data.push(10);
        data.push(20);
        data.push(30);
        data.push(3);
        data.push(40);
        data.push(50);
        data.push(60);
        data.push(3);
        data.push(70);
        data.push(80);
        data.push(90);
        data.push(3);
        data.push(128);
        data.push(128);
        data.push(128);
        let img = read_hdr(&data).unwrap();
        assert_eq!(img.width, 3);
        assert_eq!(img.height, 1);
        assert_eq!(img.rgbe[0], 10);
        assert_eq!(img.rgbe[1], 40);
        assert_eq!(img.rgbe[2], 70);
        assert_eq!(img.rgbe[3], 128);
    }

    #[test]
    fn rle_mixed_literal_and_repeat() {
        let mut data = Vec::new();
        data.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n");
        data.extend_from_slice(b"-Y 1 +X 4\n");
        data.push(2);
        data.push(2);
        data.push(0);
        data.push(4);
        for _ch in 0..4 {
            data.push(2);
            data.push(100);
            data.push(110);
            data.push(130);
            data.push(120);
        }
        let img = read_hdr(&data).unwrap();
        assert_eq!(img.width, 4);
        assert_eq!(img.rgbe[0], 100);
        assert_eq!(img.rgbe[4], 110);
        assert_eq!(img.rgbe[8], 120);
        assert_eq!(img.rgbe[12], 120);
    }

    #[test]
    fn encode_zero_gives_zero_exponent() {
        let enc = encode_linear_to_rgbe([0.0, 0.0, 0.0]);
        assert_eq!(enc, [0, 0, 0, 0]);
    }

    #[test]
    fn decode_zero_exponent_gives_zero() {
        let dec = decode_rgbe([255, 255, 255, 0]);
        assert_eq!(dec, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn display_image_single_pixel() {
        let img = ImageRgbe { width: 1, height: 1, rgbe: vec![255, 255, 255, 136], ..Default::default() };
        let thumb = display_image(&img, 16);
        assert_eq!(thumb.width, 1);
        assert_eq!(thumb.height, 1);
        assert_eq!(thumb.rgba.len(), 4);
        assert!(thumb.rgba[0] > 100);
        assert!(thumb.rgba[1] > 100);
        assert!(thumb.rgba[2] > 100);
        assert_eq!(thumb.rgba[3], 255);
    }

    #[test]
    fn fit_already_small_returns_clone() {
        let img = ImageRgbe { width: 10, height: 5, rgbe: vec![0u8; 10 * 5 * 4], ..Default::default() };
        let fit_img = fit(&img, 100, 100);
        assert_eq!(fit_img.width, 10);
        assert_eq!(fit_img.height, 5);
        assert_eq!(fit_img.rgbe, img.rgbe);
    }

    #[test]
    fn encode_decode_round_trip() {
        for rgb in [[0.0, 0.0, 0.0], [0.1, 0.2, 0.3], [1.0, 1.0, 1.0], [10.0, 10.0, 10.0], [100.0, 50.0, 25.0], [0.001, 0.002, 0.003]] {
            let enc = encode_linear_to_rgbe(rgb);
            let dec = decode_rgbe(enc);
            if rgb[0] == 0.0 && rgb[1] == 0.0 && rgb[2] == 0.0 {
                assert_eq!(dec, [0.0, 0.0, 0.0]);
            } else {
                for i in 0..3 {
                    let rel_error = (dec[i] - rgb[i]).abs() / rgb[i].max(1e-12);
                    assert!(rel_error < 0.02, "round trip failed for {:?}: got {:?}, rel error {}", rgb, dec, rel_error);
                }
            }
        }
    }

    #[test]
    fn fit_very_wide_image_maintains_aspect() {
        let img = ImageRgbe { width: 1000, height: 1, rgbe: vec![0u8; 1000 * 1 * 4], ..Default::default() };
        let fit_img = fit(&img, 100, 100);
        assert_eq!(fit_img.width, 100);
        assert_eq!(fit_img.height, 1);
    }

    #[test]
    fn fit_very_tall_image_maintains_aspect() {
        let img = ImageRgbe { width: 1, height: 1000, rgbe: vec![0u8; 1 * 1000 * 4], ..Default::default() };
        let fit_img = fit(&img, 100, 100);
        assert_eq!(fit_img.width, 1);
        assert_eq!(fit_img.height, 100);
    }

    /// A map 64 x 32 of a sky of many colours whose middle is about `middle`, with a sun, over dark ground.
    fn sky(middle: f64) -> ImageRgbe {
        let px = |i: u32| {
            let light = if i == 70 {
                9000.0
            } else if i >= 64 * 16 {
                0.01
            } else {
                0.5 + f64::from(i * 37 % 1000) / 1000.0
            };
            encode_linear_to_rgbe([light * 0.8, light, light * 1.3].map(|v| v * middle))
        };
        ImageRgbe { width: 64, height: 32, rgbe: (0..64 * 32).flat_map(px).collect(), ..Default::default() }
    }

    #[test]
    fn a_sky_of_relative_values_is_a_clear_day() {
        for middle in [0.01, 0.35, 0.8, 5.0] {
            let r = reading("mine", &sky(middle));
            assert_eq!(r.values, "relative");
            assert!((r.middle / middle - 1.0).abs() < 0.1, "{middle}: {r:?}");
            assert!((r.nits * r.middle / DAY_SKY - 1.0).abs() < 1e-9, "{middle}: {r:?}");
        }
    }

    #[test]
    fn calibrated_skies_charts_and_the_bundled_sky_are_read_as_they_were() {
        let r = reading("mine", &sky(3000.0));
        assert_eq!((r.nits, r.values), (1.0, "calibrated"));
        let even = ImageRgbe { width: 4, height: 2, rgbe: [128, 128, 128, 129].repeat(8), ..Default::default() };
        assert_eq!((reading("mine", &even).nits, reading("mine", &even).values), (1.0, "chart"));
        let two = ImageRgbe {
            width: 32,
            height: 16,
            rgbe: [[128, 0, 0, 129].repeat(16), [0, 0, 128, 129].repeat(16)].concat().repeat(16),
            ..Default::default()
        };
        assert_eq!((reading("mine", &two).nits, reading("mine", &two).values), (1.0, "chart"));
        for img in [sky(0.35), sky(3000.0), even] {
            assert_eq!(reading(ITEM_NITS[0].0, &img).nits, 8000.0);
        }
        assert_eq!(reading("mine", &ImageRgbe::default()).nits, 1.0, "no pixels");
    }

    #[test]
    fn a_said_brightness_wins_over_what_the_values_look_like() {
        for middle in [0.35, 3000.0] {
            let r = reading("mine", &ImageRgbe { nits: Some(40.0), ..sky(middle) });
            assert_eq!((r.nits, r.values), (40.0, "given"));
        }
        assert_eq!(reading("mine", &ImageRgbe { nits: Some(f64::NAN), ..sky(3000.0) }).values, "calibrated", "a damaged number is no number");
    }

    /// The bundled sky as a user's own file is the bundled sky.
    #[test]
    fn the_bundled_sky_as_a_file_is_as_bright_as_the_item() {
        let img = read_hdr(include_bytes!("../../../assets/library/sample/hdri/kloofendal_48d_partly_cloudy_puresky_1k.hdr")).unwrap();
        let r = reading("copy", &img);
        assert_eq!(r.values, "relative");
        assert!((r.nits / 8000.0 - 1.0).abs() < 0.01, "{r:?}");
    }
}
