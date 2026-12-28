use crate::converters::docx_native::write_paragraphs_to_docx;
use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use docforge_pdf::{images_to_pdf, PdfEngine};
use docforge_tools::{ExternalToolKind, ToolRegistry};
use image::ImageFormat;
use std::path::Path;

const IMAGE_SOURCES: &[FormatId] = &[
    FormatId::Png,
    FormatId::Jpg,
    FormatId::Webp,
    FormatId::Bmp,
    FormatId::Tiff,
];

pub fn edges() -> Vec<ConversionEdge> {
    let mut out = Vec::new();

    // Изображение -> PDF (нативно через lopdf, без внешних движков)
    for &img in IMAGE_SOURCES {
        out.push(ConversionEdge {
            from: img,
            to: FormatId::Pdf,
            converter: ConverterId::NativeImageToPdf,
            cost: 12,
            requires_tool: None,
        });
        // PDF -> Изображение (через PDFium)
        out.push(ConversionEdge {
            from: FormatId::Pdf,
            to: img,
            converter: ConverterId::PdfiumToImage,
            cost: 12,
            requires_tool: Some(ExternalToolKind::Pdfium),
        });
    }

    // PDF -> TXT / MD / HTML / DOCX (через PDFium + нативный генератор DOCX)
    out.push(ConversionEdge {
        from: FormatId::Pdf,
        to: FormatId::Txt,
        converter: ConverterId::PdfiumToText,
        cost: 12,
        requires_tool: Some(ExternalToolKind::Pdfium),
    });
    out.push(ConversionEdge {
        from: FormatId::Pdf,
        to: FormatId::Md,
        converter: ConverterId::PdfiumToMd,
        cost: 15,
        requires_tool: Some(ExternalToolKind::Pdfium),
    });
    out.push(ConversionEdge {
        from: FormatId::Pdf,
        to: FormatId::Html,
        converter: ConverterId::PdfiumToHtml,
        cost: 16,
        requires_tool: Some(ExternalToolKind::Pdfium),
    });
    out.push(ConversionEdge {
        from: FormatId::Pdf,
        to: FormatId::Docx,
        converter: ConverterId::PdfiumToDocx,
        cost: 22,
        requires_tool: Some(ExternalToolKind::Pdfium),
    });

    out
}

pub fn convert_image_to_pdf(input: &Path, output: &Path) -> Result<()> {
    images_to_pdf(&[input.to_path_buf()], output)?;
    Ok(())
}

pub fn convert_pdf_to_image(
    input: &Path,
    output: &Path,
    target: FormatId,
    render_width: u32,
    tools: &ToolRegistry,
) -> Result<()> {
    let engine = PdfEngine::new(tools.clone());
    let png_bytes = engine.render_page_png(input, 0, render_width.clamp(400, 4096))?;

    if target == FormatId::Png {
        std::fs::write(output, png_bytes.as_ref())?;
        return Ok(());
    }

    let img = image::load_from_memory(png_bytes.as_ref())
        .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;

    match target {
        FormatId::Jpg => img
            .to_rgb8()
            .save_with_format(output, ImageFormat::Jpeg)
            .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?,
        FormatId::Webp => img
            .save_with_format(output, ImageFormat::WebP)
            .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?,
        FormatId::Bmp => img
            .save_with_format(output, ImageFormat::Bmp)
            .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?,
        FormatId::Tiff => img
            .save_with_format(output, ImageFormat::Tiff)
            .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?,
        other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
    }

    Ok(())
}

pub fn convert_pdf_to_txt(input: &Path, output: &Path, tools: &ToolRegistry) -> Result<()> {
    let engine = PdfEngine::new(tools.clone());
    let pages = engine.extract_all_text(input)?;
    let joined = pages.join("\n\n--- Страница ---\n\n");
    std::fs::write(output, joined)?;
    Ok(())
}

pub fn convert_pdf_to_md(input: &Path, output: &Path, tools: &ToolRegistry) -> Result<()> {
    let engine = PdfEngine::new(tools.clone());
    let pages = engine.extract_all_text(input)?;
    let md = pages
        .into_iter()
        .enumerate()
        .map(|(i, text)| format!("## Страница {}\n\n{}", i + 1, text.trim()))
        .collect::<Vec<_>>()
        .join("\n\n---\n\n");
    std::fs::write(output, md)?;
    Ok(())
}

pub fn convert_pdf_to_html(input: &Path, output: &Path, tools: &ToolRegistry) -> Result<()> {
    let engine = PdfEngine::new(tools.clone());
    let pages = engine.extract_all_text(input)?;
    let body = pages
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let escaped = text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            format!("<section><h3>Страница {}</h3><pre>{}</pre></section>", i + 1, escaped)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let html = format!(
        "<!doctype html>\n<html lang=\"ru\">\n<head><meta charset=\"utf-8\"><style>body{{font-family:Segoe UI,Arial,sans-serif;max-width:900px;margin:2rem auto;}}pre{{white-space:pre-wrap;}}</style></head>\n<body>\n{body}\n</body>\n</html>\n"
    );
    std::fs::write(output, html)?;
    Ok(())
}

pub fn convert_pdf_to_docx(input: &Path, output: &Path, tools: &ToolRegistry) -> Result<()> {
    let engine = PdfEngine::new(tools.clone());
    let pages = engine.extract_all_text(input)?;
    let mut paragraphs = Vec::new();
    for (idx, page_text) in pages.into_iter().enumerate() {
        if idx > 0 {
            paragraphs.push("\x0C".to_string());
        }
        for line in page_text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                paragraphs.push(trimmed.to_string());
            }
        }
    }
    write_paragraphs_to_docx(&paragraphs, output)
}
