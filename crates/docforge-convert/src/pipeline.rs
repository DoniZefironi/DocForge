use crate::converters::tesseract_ocr::ocr_pdf_to_searchable_pdf;
use crate::graph::ConverterEngine;
use docforge_core::{DocForgeError, FormatId, Result};
use docforge_pdf::{
    apply_text_overlay, compress_pdf, encrypt_pdf, merge_pdfs, rotate_pages, TextOverlaySpec,
};
use docforge_tools::ToolRegistry;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PipelineStep {
    MergePdfs,
    RotatePages { delta_degrees: i32 },
    WatermarkText { text: String, font_size: f32 },
    OcrSearchable { lang: String, render_width: u32 },
    CompressPdf,
    EncryptPdf { user_password: String },
    ConvertTo { target_format: FormatId },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineTemplate {
    pub id: String,
    pub name: String,
    pub description: String,
    pub steps: Vec<PipelineStep>,
}

impl PipelineTemplate {
    pub fn builtins() -> Vec<Self> {
        vec![
            Self {
                id: "merge_compress_watermark".to_string(),
                name: "Склеить → Сжать → Водяной знак".to_string(),
                description: "Объединяет выбранные PDF, оптимизирует размер и накладывает штамп на все страницы.".to_string(),
                steps: vec![
                    PipelineStep::MergePdfs,
                    PipelineStep::CompressPdf,
                    PipelineStep::WatermarkText {
                        text: "CONFIDENTIAL".to_string(),
                        font_size: 18.0,
                    },
                ],
            },
            Self {
                id: "merge_ocr_compress".to_string(),
                name: "Склеить → OCR (RU+EN) → Сжать".to_string(),
                description: "Объединяет сканы PDF, добавляет текстовый слой через Tesseract OCR и сжимает файл.".to_string(),
                steps: vec![
                    PipelineStep::MergePdfs,
                    PipelineStep::OcrSearchable {
                        lang: "rus+eng".to_string(),
                        render_width: 2200,
                    },
                    PipelineStep::CompressPdf,
                ],
            },
            Self {
                id: "merge_encrypt".to_string(),
                name: "Склеить → Защитить паролем".to_string(),
                description: "Объединяет PDF-документы в один и защищает итоговый файл паролем.".to_string(),
                steps: vec![
                    PipelineStep::MergePdfs,
                    PipelineStep::EncryptPdf {
                        user_password: "change-me".to_string(),
                    },
                ],
            },
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineStepLog {
    pub step_index: usize,
    pub label: String,
    pub duration_ms: u128,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineReport {
    pub output_path: String,
    pub final_size_bytes: u64,
    pub steps_log: Vec<PipelineStepLog>,
}

/// Последовательно выполняет конвейер шагов обработки над входными файлами.
pub async fn run_pipeline(
    inputs: &[PathBuf],
    output: &Path,
    steps: &[PipelineStep],
    engine: &ConverterEngine,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<PipelineReport> {
    if inputs.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Добавьте хотя бы один входной файл для конвейера".into(),
        ));
    }
    if steps.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Конвейер должен содержать минимум один шаг".into(),
        ));
    }

    let temp = tempfile::tempdir()?;
    let mut current_files = inputs.to_vec();
    let mut current_format = FormatId::from_path(&current_files[0]).unwrap_or(FormatId::Pdf);
    let mut logs = Vec::with_capacity(steps.len());

    for (idx, step) in steps.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(DocForgeError::Cancelled);
        }

        let t0 = Instant::now();
        let next_pdf = temp.path().join(format!("stage_{idx}.pdf"));

        match step {
            PipelineStep::MergePdfs => {
                // Если среди входов есть не-PDF (например, картинки), конвертируем их сначала в PDF
                let mut pdf_inputs = Vec::with_capacity(current_files.len());
                for (f_idx, path) in current_files.iter().enumerate() {
                    let fmt = FormatId::from_path(path).unwrap_or(FormatId::Pdf);
                    if fmt == FormatId::Pdf {
                        pdf_inputs.push(path.clone());
                    } else {
                        let converted = temp.path().join(format!("pre_{idx}_{f_idx}.pdf"));
                        engine
                            .execute(path, &converted, fmt, FormatId::Pdf, tools, cancel.clone())
                            .await?;
                        pdf_inputs.push(converted);
                    }
                }

                let total_pages = if pdf_inputs.len() == 1 {
                    std::fs::copy(&pdf_inputs[0], &next_pdf)?;
                    1
                } else {
                    merge_pdfs(&pdf_inputs, &next_pdf)?
                };
                current_files = vec![next_pdf];
                current_format = FormatId::Pdf;
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: "Склейка PDF".into(),
                    duration_ms: t0.elapsed().as_millis(),
                    details: format!("Объединено файлов: {}, страниц: {total_pages}", pdf_inputs.len()),
                });
            }
            PipelineStep::RotatePages { delta_degrees } => {
                let src = require_single_pdf(&current_files, current_format)?;
                rotate_pages(src, &next_pdf, &[], *delta_degrees)?;
                current_files = vec![next_pdf];
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: format!("Поворот на {delta_degrees}°"),
                    duration_ms: t0.elapsed().as_millis(),
                    details: "Все страницы повёрнуты".into(),
                });
            }
            PipelineStep::WatermarkText { text, font_size } => {
                let src = require_single_pdf(&current_files, current_format)?;
                apply_text_overlay(
                    src,
                    &next_pdf,
                    &TextOverlaySpec {
                        page: None,
                        text: text.clone(),
                        x_ratio: 0.08,
                        y_ratio: 0.92,
                        font_size: *font_size,
                    },
                )?;
                current_files = vec![next_pdf];
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: "Водяной знак".into(),
                    duration_ms: t0.elapsed().as_millis(),
                    details: format!("Наложен текст «{text}»"),
                });
            }
            PipelineStep::OcrSearchable { lang, render_width } => {
                let src = require_single_pdf(&current_files, current_format)?;
                let pages = ocr_pdf_to_searchable_pdf(
                    src,
                    &next_pdf,
                    lang,
                    *render_width,
                    tools,
                    cancel.clone(),
                )
                .await?;
                current_files = vec![next_pdf];
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: format!("OCR ({lang})"),
                    duration_ms: t0.elapsed().as_millis(),
                    details: format!("Распознано страниц: {pages}"),
                });
            }
            PipelineStep::CompressPdf => {
                let src = require_single_pdf(&current_files, current_format)?;
                let res = compress_pdf(src, &next_pdf)?;
                current_files = vec![next_pdf];
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: "Сжатие PDF".into(),
                    duration_ms: t0.elapsed().as_millis(),
                    details: format!(
                        "{} Б → {} Б (−{:.1}%)",
                        res.before_bytes, res.after_bytes, res.saved_percent
                    ),
                });
            }
            PipelineStep::EncryptPdf { user_password } => {
                let src = require_single_pdf(&current_files, current_format)?;
                let scheme = encrypt_pdf(src, &next_pdf, user_password, None, tools).await?;
                current_files = vec![next_pdf];
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: "Защита паролем".into(),
                    duration_ms: t0.elapsed().as_millis(),
                    details: format!("Схема: {scheme}"),
                });
            }
            PipelineStep::ConvertTo { target_format } => {
                let src = current_files
                    .first()
                    .ok_or_else(|| DocForgeError::InvalidArgument("Нет входного файла".into()))?;
                let next_converted = temp
                    .path()
                    .join(format!("stage_{idx}.{}", target_format.extension()));
                engine
                    .execute(
                        src,
                        &next_converted,
                        current_format,
                        *target_format,
                        tools,
                        cancel.clone(),
                    )
                    .await?;
                current_files = vec![next_converted];
                current_format = *target_format;
                logs.push(PipelineStepLog {
                    step_index: idx + 1,
                    label: format!("Конвертация → {target_format}"),
                    duration_ms: t0.elapsed().as_millis(),
                    details: format!("Формат изменён на {target_format}"),
                });
            }
        }
    }

    let final_src = current_files
        .first()
        .ok_or_else(|| DocForgeError::InvalidArgument("Конвейер не произвёл выходной файл".into()))?;
    std::fs::copy(final_src, output)?;
    let final_size_bytes = std::fs::metadata(output)?.len();

    Ok(PipelineReport {
        output_path: output.display().to_string(),
        final_size_bytes,
        steps_log: logs,
    })
}

fn require_single_pdf(files: &[PathBuf], current_format: FormatId) -> Result<&PathBuf> {
    if current_format != FormatId::Pdf {
        return Err(DocForgeError::InvalidArgument(format!(
            "Этот шаг требует PDF-файл, но текущий формат конвейера — {current_format}"
        )));
    }
    if files.len() > 1 {
        return Err(DocForgeError::InvalidArgument(
            "Передано несколько файлов — добавьте шаг «Склеить PDF» в начало конвейера".into(),
        ));
    }
    files
        .first()
        .ok_or_else(|| DocForgeError::InvalidArgument("Нет входного файла".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use docforge_pdf::PdfEngine;

    #[tokio::test]
    async fn executes_multistep_pdf_pipeline() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.pdf");
        let b = dir.path().join("b.pdf");
        let out = dir.path().join("final.pdf");

        PdfEngine::generate_benchmark_pdf(&a, 2).unwrap();
        PdfEngine::generate_benchmark_pdf(&b, 1).unwrap();

        let steps = vec![
            PipelineStep::MergePdfs,
            PipelineStep::RotatePages { delta_degrees: 90 },
            PipelineStep::WatermarkText {
                text: "APPROVED".into(),
                font_size: 16.0,
            },
            PipelineStep::CompressPdf,
            PipelineStep::EncryptPdf {
                user_password: "123".into(),
            },
        ];

        let report = run_pipeline(
            &[a, b],
            &out,
            &steps,
            &ConverterEngine::new(),
            &ToolRegistry::new(),
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(report.steps_log.len(), 5);
        assert!(report.final_size_bytes > 0);
    }
}
