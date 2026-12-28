pub mod batch;
pub mod converters;
pub mod graph;
pub mod pipeline;

pub use batch::{expand_input_paths, run_batch_conversion, BatchItemResult};
pub use converters::tesseract_ocr::{ocr_pdf_to_searchable_pdf, ocr_pdf_to_text_or_docx};
pub use graph::{ConversionEdge, ConversionPlan, ConversionStep, ConverterEngine, PlannedStep};
pub use pipeline::{
    run_pipeline, PipelineReport, PipelineStep, PipelineStepLog, PipelineTemplate,
};
