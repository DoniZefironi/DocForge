use crate::converters::docx_native::write_paragraphs_to_docx;
use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use docforge_pdf::{merge_pdfs, PdfEngine};
use docforge_tools::{run_external_command, ExternalToolKind, ToolRegistry};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const OCR_IMAGE_SOURCES: &[FormatId] = &[
    FormatId::Png,
    FormatId::Jpg,
    FormatId::Webp,
    FormatId::Bmp,
    FormatId::Tiff,
];

pub fn edges() -> Vec<ConversionEdge> {
    let mut out = Vec::new();
    for &img in OCR_IMAGE_SOURCES {
        out.push(ConversionEdge {
            from: img,
            to: FormatId::Txt,
            converter: ConverterId::TesseractOcr,
            cost: 18,
            requires_tool: Some(ExternalToolKind::Tesseract),
        });
    }
    out
}

fn require_tesseract(tools: &ToolRegistry) -> Result<PathBuf> {
    let info = tools.detect(ExternalToolKind::Tesseract);
    info.path.ok_or_else(|| DocForgeError::ExternalToolMissing {
        tool: "Tesseract OCR".to_string(),
        hint: info.install_hint,
    })
}

/// Распознаёт текст с изображения в UTF-8 `.txt` через внешний процесс Tesseract OCR.
pub async fn ocr_image_to_txt(
    input: &Path,
    output: &Path,
    lang: &str,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<()> {
    let tess = require_tesseract(tools)?;
    let temp = tempfile::tempdir()?;
    let out_base = temp.path().join("ocr_out");

    let args = vec![
        input.to_string_lossy().into_owned(),
        out_base.to_string_lossy().into_owned(),
        "-l".to_string(),
        if lang.trim().is_empty() {
            "rus+eng".to_string()
        } else {
            lang.trim().to_string()
        },
    ];

    run_external_command("Tesseract OCR", &tess, &args, Duration::from_secs(120), cancel).await?;
    let produced = temp.path().join("ocr_out.txt");
    if !produced.exists() {
        return Err(DocForgeError::ExternalToolFailed {
            tool: "Tesseract OCR".to_string(),
            details: "Файл результата OCR не был создан".to_string(),
        });
    }
    std::fs::copy(produced, output)?;
    Ok(())
}

/// Создаёт searchable PDF (изображение + невидимый текстовый слой) из одного изображения.
pub async fn ocr_image_to_searchable_pdf(
    input: &Path,
    output: &Path,
    lang: &str,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<()> {
    let tess = require_tesseract(tools)?;
    let temp = tempfile::tempdir()?;
    let out_base = temp.path().join("ocr_pdf");

    let args = vec![
        input.to_string_lossy().into_owned(),
        out_base.to_string_lossy().into_owned(),
        "-l".to_string(),
        if lang.trim().is_empty() {
            "rus+eng".to_string()
        } else {
            lang.trim().to_string()
        },
        "pdf".to_string(),
    ];

    run_external_command("Tesseract OCR", &tess, &args, Duration::from_secs(180), cancel).await?;
    let produced = temp.path().join("ocr_pdf.pdf");
    if !produced.exists() {
        return Err(DocForgeError::ExternalToolFailed {
            tool: "Tesseract OCR".to_string(),
            details: "Searchable PDF не был создан".to_string(),
        });
    }
    std::fs::copy(produced, output)?;
    Ok(())
}

/// Преобразует скан-PDF в Searchable PDF (рендер страниц через PDFium → OCR каждой страницы → склейка).
pub async fn ocr_pdf_to_searchable_pdf(
    input: &Path,
    output: &Path,
    lang: &str,
    render_width: u32,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<u32> {
    let _ = require_tesseract(tools)?;
    let temp = tempfile::tempdir()?;
    let pages_dir = temp.path().join("pages");
    let ocr_dir = temp.path().join("ocr_pdfs");
    std::fs::create_dir_all(&ocr_dir)?;

    let engine = PdfEngine::new(tools.clone());
    let page_images =
        engine.export_pages_to_images(input, &pages_dir, FormatId::Png, render_width.clamp(1200, 3200), None)?;

    if page_images.is_empty() {
        return Err(DocForgeError::PdfEngine("В документе нет страниц для OCR".into()));
    }

    let mut page_pdfs = Vec::with_capacity(page_images.len());
    for (idx, img_path) in page_images.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(DocForgeError::Cancelled);
        }
        let page_pdf = ocr_dir.join(format!("p_{idx:04}.pdf"));
        ocr_image_to_searchable_pdf(img_path, &page_pdf, lang, tools, cancel.clone()).await?;
        page_pdfs.push(page_pdf);
    }

    let count = page_pdfs.len() as u32;
    if page_pdfs.len() == 1 {
        std::fs::copy(&page_pdfs[0], output)?;
    } else {
        merge_pdfs(&page_pdfs, output)?;
    }
    Ok(count)
}

/// Распознаёт текст со всех страниц скан-PDF и сохраняет в `.txt` или `.docx`.
pub async fn ocr_pdf_to_text_or_docx(
    input: &Path,
    output: &Path,
    target: FormatId,
    lang: &str,
    render_width: u32,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<u32> {
    let _ = require_tesseract(tools)?;
    let temp = tempfile::tempdir()?;
    let pages_dir = temp.path().join("pages");
    let txt_dir = temp.path().join("txt");
    std::fs::create_dir_all(&txt_dir)?;

    let engine = PdfEngine::new(tools.clone());
    let page_images =
        engine.export_pages_to_images(input, &pages_dir, FormatId::Png, render_width.clamp(1200, 3200), None)?;

    let mut page_texts = Vec::with_capacity(page_images.len());
    for (idx, img_path) in page_images.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(DocForgeError::Cancelled);
        }
        let txt_path = txt_dir.join(format!("p_{idx:04}.txt"));
        ocr_image_to_txt(img_path, &txt_path, lang, tools, cancel.clone()).await?;
        page_texts.push(std::fs::read_to_string(txt_path)?);
    }

    let count = page_texts.len() as u32;
    match target {
        FormatId::Txt => {
            std::fs::write(output, page_texts.join("\n\n--- Страница ---\n\n"))?;
        }
        FormatId::Docx => {
            let mut paragraphs = Vec::new();
            for (i, text) in page_texts.into_iter().enumerate() {
                if i > 0 {
                    paragraphs.push("\x0C".to_string());
                }
                for line in text.lines() {
                    let t = line.trim();
                    if !t.is_empty() {
                        paragraphs.push(t.to_string());
                    }
                }
            }
            write_paragraphs_to_docx(&paragraphs, output)?;
        }
        other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
    }

    Ok(count)
}
