use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{imageops, ImageEncoder, RgbaImage};
use sha2::{Digest, Sha256};

pub const MAX_PIXELS: u64 = 16_777_216;
pub const MAX_IMAGE: usize = 8 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

pub struct Picture {
    pub(super) png: Vec<u8>,
    pub(super) hash: Vec<u8>,
    pub(super) thumbnail: String,
    pub(super) dimensions: String,
}

pub(super) fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes).write_image(
        rgba,
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

impl Picture {
    pub fn encode(width: u32, height: u32, rgba: &[u8]) -> Result<Self> {
        let pixels = u64::from(width) * u64::from(height);
        ensure!(
            (1..=MAX_PIXELS).contains(&pixels) && rgba.len() == pixels as usize * 4,
            "图片尺寸无效或超过 1600 万像素"
        );
        let full = png(width, height, rgba)?;
        ensure!(full.len() <= MAX_IMAGE, "图片过大，请复制小于 8 MiB 的图片");
        let thumb = if width <= 256 && height <= 144 {
            full.clone()
        } else {
            let ratio = (256.0 / width as f64).min(144.0 / height as f64);
            let image =
                image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, rgba).unwrap();
            let small = imageops::thumbnail(
                &image,
                (width as f64 * ratio).round().max(1.) as u32,
                (height as f64 * ratio).round().max(1.) as u32,
            );
            png(small.width(), small.height(), &small)?
        };
        Ok(Self {
            hash: Sha256::digest(&full).to_vec(),
            png: full,
            thumbnail: STANDARD.encode(thumb),
            dimensions: format!("{width} × {height}"),
        })
    }
    pub fn pixels(&self) -> Result<RgbaImage> {
        Ok(image::load_from_memory_with_format(&self.png, image::ImageFormat::Png)?.into_rgba8())
    }
}
pub fn encode_icon(pixels: &[u8; 32 * 32 * 4]) -> Result<String> {
    Ok(STANDARD.encode(png(32, 32, pixels)?))
}

pub fn thumbnail_rgba(encoded: &str) -> Result<RgbaImage> {
    Ok(
        image::load_from_memory_with_format(&STANDARD.decode(encoded)?, image::ImageFormat::Png)?
            .into_rgba8(),
    )
}

// Bare six-digit numbers and words such as "decade" are far more often text.
fn color(s: &str) -> Option<String> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    if (s.starts_with('#')
        || (hex.len() == 6
            && hex.bytes().any(|b| b.is_ascii_digit())
            && hex.bytes().any(|b| b.is_ascii_alphabetic())))
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return match hex.len() {
            3 | 4 => Some(format!(
                "#{}",
                hex.chars().flat_map(|c| [c, c]).collect::<String>()
            )),
            6 | 8 => Some(format!("#{hex}")),
            _ => None,
        };
    }
    let (name, args) = s.strip_suffix(')')?.split_once('(')?;
    let parts: Vec<_> = if args.contains(',') {
        let fields: Vec<_> = args.split(',').map(str::trim).collect();
        if !(3..=4).contains(&fields.len()) {
            return None;
        }
        fields
    } else {
        let (components, alpha) = args
            .split_once('/')
            .map_or((args, None), |(c, a)| (c, Some(a.trim())));
        let mut fields: Vec<_> = components.split_whitespace().collect();
        if fields.len() != 3 {
            return None;
        }
        fields.extend(alpha);
        fields
    };
    fn number(s: &str, max: f64) -> Option<f64> {
        let value = s.parse::<f64>().ok()?;
        (0.0..=max).contains(&value).then_some(value / max)
    }
    fn channel(s: &str, max: f64) -> Option<f64> {
        if let Some(percent) = s.strip_suffix('%') {
            number(percent, 100.)
        } else {
            number(s, max)
        }
    }
    let channels = match name {
        "rgb" | "rgba" => [
            channel(parts[0], 255.)?,
            channel(parts[1], 255.)?,
            channel(parts[2], 255.)?,
        ],
        "hsl" | "hsla" => {
            let h = parts[0]
                .strip_suffix("deg")
                .unwrap_or(parts[0])
                .parse::<f64>()
                .ok()?;
            if !h.is_finite() {
                return None;
            }
            let s = number(parts[1].strip_suffix('%')?, 100.)?;
            let l = number(parts[2].strip_suffix('%')?, 100.)?;
            let f = |n: f64| {
                let k = (n + h / 30.).rem_euclid(12.);
                l - s * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.)
            };
            [f(0.), f(8.), f(4.)]
        }
        _ => return None,
    };
    let byte = |v: f64| format!("{:02x}", (v * 255.).round() as u8);
    let mut result = String::from("#");
    for c in channels {
        result.push_str(&byte(c));
    }
    if let Some(a) = parts.get(3) {
        result.push_str(&byte(channel(a, 1.)?));
    }
    Some(result)
}
pub(super) fn classify(text: &str) -> (&'static str, String) {
    let value = text.trim();
    if value.len() <= 100 {
        if let Some(hex) = color(&value.to_ascii_lowercase()) {
            return ("color", hex);
        }
    }
    if value.len() <= 8192 && !value.chars().any(char::is_whitespace) {
        let url = if value
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case("www."))
        {
            format!("https://{value}")
        } else {
            value.to_string()
        };
        if url
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
            || url
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        {
            if let Ok(parsed) = url::Url::parse(&url) {
                if let Some(host) = parsed.host_str() {
                    return ("link", host.to_owned());
                }
            }
        }
    }
    ("text", String::new())
}
