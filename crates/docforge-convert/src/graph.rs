use crate::converters::{
    docx_native, ebook_native, image_converter, libreoffice, markdown, pandoc, pdf_native,
    spreadsheet_native, tesseract_ocr,
};
use docforge_core::{ConversionOptions, DocForgeError, FormatId, Result};
use docforge_tools::{ExternalToolKind, ToolRegistry};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::Path;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConverterId {
    NativeImage,
    NativeImageToPdf,
    PdfiumToImage,
    PdfiumToText,
    PdfiumToMd,
    PdfiumToHtml,
    PdfiumToDocx,
    NativeDocxToText,
    NativeDocxToMd,
    NativeDocxToHtml,
    NativeTextToDocx,
    NativeMarkdownToHtml,
    NativeTextToHtml,
    NativeSpreadsheet,
    NativeEbook,
    TesseractOcr,
    Pandoc,
    LibreOffice,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionEdge {
    pub from: FormatId,
    pub to: FormatId,
    pub converter: ConverterId,
    /// Чем меньше вес, тем выше качество/скорость маршрута.
    pub cost: u32,
    pub requires_tool: Option<ExternalToolKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedStep {
    pub from: FormatId,
    pub to: FormatId,
    pub converter: ConverterId,
    pub cost: u32,
}

pub type ConversionStep = PlannedStep;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionPlan {
    pub from: FormatId,
    pub to: FormatId,
    pub steps: Vec<PlannedStep>,
    pub total_cost: u32,
}

#[derive(Clone)]
pub struct ConverterEngine {
    edges: Vec<ConversionEdge>,
}

impl Default for ConverterEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ConverterEngine {
    pub fn new() -> Self {
        let mut edges = Vec::new();
        edges.extend(image_converter::edges());
        edges.extend(pdf_native::edges());
        edges.extend(docx_native::edges());
        edges.extend(spreadsheet_native::edges());
        edges.extend(ebook_native::edges());
        edges.extend(markdown::edges());
        edges.extend(tesseract_ocr::edges());
        edges.extend(pandoc::edges());
        edges.extend(libreoffice::edges());
        Self { edges }
    }

    pub fn edges(&self) -> &[ConversionEdge] {
        &self.edges
    }

    /// Возвращает список доступных целевых форматов для данного исходного формата.
    pub fn reachable_targets(&self, from: FormatId, tools: &ToolRegistry) -> Vec<FormatId> {
        FormatId::ALL
            .iter()
            .copied()
            .filter(|&target| target != from && self.plan(from, target, tools).is_ok())
            .collect()
    }

    /// Ищет оптимальный маршрут конвертации (Дейкстра, максимум 3 шага).
    pub fn plan(&self, from: FormatId, to: FormatId, tools: &ToolRegistry) -> Result<ConversionPlan> {
        if from == to {
            return Err(DocForgeError::InvalidArgument(
                "Исходный и целевой форматы совпадают".into(),
            ));
        }

        if let Some(plan) = self.dijkstra(from, to, Some(tools), 3) {
            return Ok(plan);
        }

        // Проверяем, возможен ли маршрут при установке опциональных движков
        if let Some(hypothetical) = self.dijkstra(from, to, None, 3) {
            let missing_tools: Vec<String> = hypothetical
                .steps
                .iter()
                .filter_map(|step| {
                    self.edges
                        .iter()
                        .find(|e| e.from == step.from && e.to == step.to && e.converter == step.converter)
                        .and_then(|e| e.requires_tool)
                })
                .filter(|&kind| !tools.detect(kind).available)
                .map(|kind| tools.detect(kind).display_name)
                .collect();

            let hint = if missing_tools.is_empty() {
                "Попробуйте другой целевой формат.".to_string()
            } else {
                format!("Подключите опциональный движок: {}.", missing_tools.join(", "))
            };

            return Err(DocForgeError::NoConversionPath {
                from: from.to_string(),
                to: to.to_string(),
                hint,
            });
        }

        Err(DocForgeError::NoConversionPath {
            from: from.to_string(),
            to: to.to_string(),
            hint: "Эта пара форматов пока не поддерживается.".to_string(),
        })
    }

    pub async fn execute(
        &self,
        input: &Path,
        output: &Path,
        from: FormatId,
        to: FormatId,
        tools: &ToolRegistry,
        cancel: CancellationToken,
    ) -> Result<ConversionPlan> {
        self.execute_with_options(
            input,
            output,
            from,
            to,
            &ConversionOptions::default(),
            tools,
            cancel,
        )
        .await
    }

    pub async fn execute_with_options(
        &self,
        input: &Path,
        output: &Path,
        from: FormatId,
        to: FormatId,
        options: &ConversionOptions,
        tools: &ToolRegistry,
        cancel: CancellationToken,
    ) -> Result<ConversionPlan> {
        // Спецрежим OCR: если включён OCR и вход — PDF (скан), прогоняем через Tesseract
        if options.enable_ocr && from == FormatId::Pdf {
            match to {
                FormatId::Pdf => {
                    tesseract_ocr::ocr_pdf_to_searchable_pdf(
                        input,
                        output,
                        &options.ocr_lang,
                        options.render_width,
                        tools,
                        cancel,
                    )
                    .await?;
                    return Ok(ConversionPlan {
                        from,
                        to,
                        steps: vec![PlannedStep {
                            from,
                            to,
                            converter: ConverterId::TesseractOcr,
                            cost: 20,
                        }],
                        total_cost: 20,
                    });
                }
                FormatId::Txt | FormatId::Docx => {
                    tesseract_ocr::ocr_pdf_to_text_or_docx(
                        input,
                        output,
                        to,
                        &options.ocr_lang,
                        options.render_width,
                        tools,
                        cancel,
                    )
                    .await?;
                    return Ok(ConversionPlan {
                        from,
                        to,
                        steps: vec![PlannedStep {
                            from,
                            to,
                            converter: ConverterId::TesseractOcr,
                            cost: 20,
                        }],
                        total_cost: 20,
                    });
                }
                _ => {}
            }
        }

        let plan = self.plan(from, to, tools)?;
        let temp_dir = tempfile::tempdir()?;

        let mut current_path = input.to_path_buf();
        let last_idx = plan.steps.len() - 1;

        for (idx, step) in plan.steps.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(DocForgeError::Cancelled);
            }

            let step_output = if idx == last_idx {
                output.to_path_buf()
            } else {
                temp_dir
                    .path()
                    .join(format!("step_{idx}.{}", step.to.extension()))
            };

            match step.converter {
                ConverterId::NativeImage => {
                    image_converter::convert(&current_path, &step_output, step.to)?;
                }
                ConverterId::NativeImageToPdf => {
                    pdf_native::convert_image_to_pdf(&current_path, &step_output)?;
                }
                ConverterId::PdfiumToImage => {
                    pdf_native::convert_pdf_to_image(
                        &current_path,
                        &step_output,
                        step.to,
                        options.render_width,
                        tools,
                    )?;
                }
                ConverterId::PdfiumToText => {
                    pdf_native::convert_pdf_to_txt(&current_path, &step_output, tools)?;
                }
                ConverterId::PdfiumToMd => {
                    pdf_native::convert_pdf_to_md(&current_path, &step_output, tools)?;
                }
                ConverterId::PdfiumToHtml => {
                    pdf_native::convert_pdf_to_html(&current_path, &step_output, tools)?;
                }
                ConverterId::PdfiumToDocx => {
                    pdf_native::convert_pdf_to_docx(&current_path, &step_output, tools)?;
                }
                ConverterId::NativeDocxToText => {
                    docx_native::convert_docx_to_txt(&current_path, &step_output)?;
                }
                ConverterId::NativeDocxToMd => {
                    docx_native::convert_docx_to_md(&current_path, &step_output)?;
                }
                ConverterId::NativeDocxToHtml => {
                    docx_native::convert_docx_to_html(&current_path, &step_output)?;
                }
                ConverterId::NativeTextToDocx => {
                    docx_native::convert_text_to_docx(&current_path, &step_output)?;
                }
                ConverterId::NativeMarkdownToHtml => {
                    markdown::convert_md_to_html(&current_path, &step_output)?;
                }
                ConverterId::NativeTextToHtml => {
                    markdown::convert_txt_to_html(&current_path, &step_output)?;
                }
                ConverterId::NativeSpreadsheet => {
                    spreadsheet_native::convert(&current_path, &step_output, step.from, step.to)?;
                }
                ConverterId::NativeEbook => {
                    ebook_native::convert(&current_path, &step_output, step.from, step.to)?;
                }
                ConverterId::TesseractOcr => {
                    tesseract_ocr::ocr_image_to_txt(
                        &current_path,
                        &step_output,
                        &options.ocr_lang,
                        tools,
                        cancel.clone(),
                    )
                    .await?;
                }
                ConverterId::Pandoc => {
                    pandoc::convert(
                        &current_path,
                        &step_output,
                        step.from,
                        step.to,
                        tools,
                        cancel.clone(),
                    )
                    .await?;
                }
                ConverterId::LibreOffice => {
                    libreoffice::convert(&current_path, &step_output, step.to, tools, cancel.clone()).await?;
                }
            }

            current_path = step_output;
        }

        Ok(plan)
    }

    fn dijkstra(
        &self,
        from: FormatId,
        to: FormatId,
        tools: Option<&ToolRegistry>,
        max_hops: usize,
    ) -> Option<ConversionPlan> {
        #[derive(Clone, Eq, PartialEq)]
        struct State {
            cost: u32,
            hops: usize,
            node: FormatId,
        }

        impl Ord for State {
            fn cmp(&self, other: &Self) -> Ordering {
                other
                    .cost
                    .cmp(&self.cost)
                    .then_with(|| other.hops.cmp(&self.hops))
            }
        }

        impl PartialOrd for State {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        let mut heap = BinaryHeap::new();
        let mut best_cost: HashMap<FormatId, u32> = HashMap::new();
        let mut prev: HashMap<FormatId, (FormatId, PlannedStep)> = HashMap::new();

        best_cost.insert(from, 0);
        heap.push(State {
            cost: 0,
            hops: 0,
            node: from,
        });

        while let Some(State { cost, hops, node }) = heap.pop() {
            if node == to {
                let mut steps = Vec::new();
                let mut cursor = to;
                while let Some((parent, step)) = prev.get(&cursor) {
                    steps.push(step.clone());
                    cursor = *parent;
                }
                steps.reverse();
                return Some(ConversionPlan {
                    from,
                    to,
                    steps,
                    total_cost: cost,
                });
            }

            if cost > *best_cost.get(&node).unwrap_or(&u32::MAX) || hops >= max_hops {
                continue;
            }

            for edge in self.edges.iter().filter(|e| e.from == node) {
                if let (Some(reg), Some(req)) = (tools, edge.requires_tool) {
                    if !reg.detect(req).available {
                        continue;
                    }
                }

                let next_cost = cost.saturating_add(edge.cost);
                if next_cost < *best_cost.get(&edge.to).unwrap_or(&u32::MAX) {
                    best_cost.insert(edge.to, next_cost);
                    prev.insert(
                        edge.to,
                        (
                            node,
                            PlannedStep {
                                from: edge.from,
                                to: edge.to,
                                converter: edge.converter,
                                cost: edge.cost,
                            },
                        ),
                    );
                    heap.push(State {
                        cost: next_cost,
                        hops: hops + 1,
                        node: edge.to,
                    });
                }
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_native_image_and_markdown_conversions() {
        let engine = ConverterEngine::new();
        let tools = ToolRegistry::new();

        let img_plan = engine.plan(FormatId::Png, FormatId::Webp, &tools).unwrap();
        assert_eq!(img_plan.steps.len(), 1);
        assert_eq!(img_plan.steps[0].converter, ConverterId::NativeImage);

        let md_plan = engine.plan(FormatId::Md, FormatId::Html, &tools).unwrap();
        assert_eq!(md_plan.steps.len(), 1);
        assert_eq!(md_plan.steps[0].converter, ConverterId::NativeMarkdownToHtml);
    }

    #[test]
    fn plans_multihop_md_to_pdf_when_libreoffice_exists() {
        let dir = tempfile::tempdir().unwrap();
        let fake_soffice = dir.path().join("soffice.exe");
        std::fs::write(&fake_soffice, b"stub").unwrap();

        let tools = ToolRegistry::new().with_custom_path(ExternalToolKind::LibreOffice, fake_soffice);
        let engine = ConverterEngine::new();

        let plan = engine.plan(FormatId::Md, FormatId::Pdf, &tools).unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[0].to, FormatId::Html);
        assert_eq!(plan.steps[1].to, FormatId::Pdf);
    }

    #[tokio::test]
    async fn executes_markdown_to_html_end_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("note.md");
        let output = dir.path().join("note.html");
        std::fs::write(&input, "# Привет, DocForge!\n\nТест **Markdown**.").unwrap();

        let engine = ConverterEngine::new();
        let tools = ToolRegistry::new();
        let plan = engine
            .execute(&input, &output, FormatId::Md, FormatId::Html, &tools, CancellationToken::new())
            .await
            .unwrap();

        assert_eq!(plan.steps.len(), 1);
        let html = std::fs::read_to_string(&output).unwrap();
        assert!(html.contains("<h1>Привет, DocForge!</h1>"));
        assert!(html.contains("<strong>Markdown</strong>"));
    }
}
