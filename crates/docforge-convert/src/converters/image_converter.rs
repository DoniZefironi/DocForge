use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use image::ImageFormat;
use std::path::Path;

const RASTER_FORMATS: &[FormatId] = &[
    FormatId::Png,
    FormatId::Jpg,
    FormatId::Webp,
    FormatId::Tiff,
    FormatId::Bmp,
    FormatId::Ico,
];

pub fn edges() -> Vec<ConversionEdge> {
    let mut out = Vec::new();
    for &from in RASTER_FORMATS {
        for &to in RASTER_FORMATS {
            if from != to {
                out.push(ConversionEdge {
                    from,
                    to,
                    converter: ConverterId::NativeImage,
                    cost: 10,
                    requires_tool: None,
                });
            }
        }
    }
    out
}

pub fn convert(input: &Path, output: &Path, target: FormatId) -> Result<()> {
    let img = image::open(input).map_err(|e| {
        DocForgeError::InvalidArgument(format!("Не удалось прочитать изображение {}: {e}", input.display()))
    })?;

    match target {
        FormatId::Jpg => {
            img.to_rgb8()
                .save_with_format(output, ImageFormat::Jpeg)
                .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
        }
        FormatId::Ico => {
            let resized = if img.width() > 256 || img.height() > 256 {
                img.thumbnail(256, 256)
            } else {
                img
            };
            resized
                .save_with_format(output, ImageFormat::Ico)
                .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
        }
        FormatId::Png => {
            img.save_with_format(output, ImageFormat::Png)
                .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
        }
        FormatId::Webp => {
            img.save_with_format(output, ImageFormat::WebP)
                .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
        }
        FormatId::Tiff => {
            img.save_with_format(output, ImageFormat::Tiff)
                .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
        }
        FormatId::Bmp => {
            img.save_with_format(output, ImageFormat::Bmp)
                .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
        }
        other => {
            return Err(DocForgeError::UnsupportedFormat(other.to_string()));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn converts_png_to_webp_and_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("sample.png");
        let dst_webp = dir.path().join("sample.webp");
        let dst_jpg = dir.path().join("sample.jpg");

        let img = RgbaImage::from_pixel(32, 32, Rgba([79, 140, 255, 255]));
        img.save_with_format(&src, ImageFormat::Png).unwrap();

        convert(&src, &dst_webp, FormatId::Webp).unwrap();
        convert(&src, &dst_jpg, FormatId::Jpg).unwrap();

        assert!(std::fs::metadata(&dst_webp).unwrap().len() > 0);
        assert!(std::fs::metadata(&dst_jpg).unwrap().len() > 0);
    }
}
