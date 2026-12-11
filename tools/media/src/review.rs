use super::*;
use portraits::Row;

fn collage(root: &Path, rows: &[Row], kind: &str) -> Result<()> {
    let width = 12 * 112;
    let height = rows.len().div_ceil(12) as u32 * 136;
    let mut pixels = Pixels {
        width,
        height,
        rgba: Vec::with_capacity((width * height * 4) as usize),
    };
    for y in 0..height {
        for x in 0..width {
            let value = if (x / 8 + y / 8) % 2 == 0 { 32 } else { 48 };
            pixels.rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }
    for (index, row) in rows.iter().enumerate() {
        if row.source.is_none() && matches!(kind, "canvas" | "difference") {
            continue;
        }
        let image = texture::png(&read(&root.join(format!("{}/{kind}.png", row.images)))?)?;
        let scale = (108.0 / image.width as f64).min(128.0 / image.height as f64);
        let w = (image.width as f64 * scale) as u32;
        let h = (image.height as f64 * scale) as u32;
        let left = index as u32 % 12 * 112 + (112 - w) / 2;
        let top = index as u32 / 12 * 136;
        for y in 0..h {
            for x in 0..w {
                let from =
                    ((y * image.height / h * image.width + x * image.width / w) * 4) as usize;
                let to = (((top + y) * width + left + x) * 4) as usize;
                let alpha = u32::from(image.rgba[from + 3]);
                for channel in 0..3 {
                    pixels.rgba[to + channel] = ((u32::from(image.rgba[from + channel]) * alpha
                        + u32::from(pixels.rgba[to + channel]) * (255 - alpha))
                        / 255) as u8;
                }
            }
        }
    }
    super::write(&root.join(format!("collage-{kind}.png")), &pixels.png()?)
}
pub fn write(root: &Path, rows: &[Row]) -> Result<()> {
    let data = serde_json::to_string(rows)?.replace('<', "\\u003c");
    super::write(
        &root.join("index.html"),
        include_str!("viewer.html")
            .replace("__PORTRAITS__", &data)
            .as_bytes(),
    )?;
    for kind in ["gamecube", "canvas", "decoded", "difference"] {
        collage(root, rows, kind)?;
    }
    Ok(())
}
