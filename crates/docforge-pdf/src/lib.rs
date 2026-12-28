pub mod cache;
pub mod direct_edit;
pub mod engine;
pub mod forms;
pub mod operations;
pub mod security;

pub use cache::{CacheKey, CacheStats, PageRenderCache};
pub use direct_edit::{redact_and_replace_box, replace_pdf_text, PageObjectInfo, RedactReplaceSpec};
pub use engine::{PageSearchMatch, PdfDocumentMeta, PdfEngine};
pub use forms::{
    add_form_field, fill_form_fields, list_form_fields, FormFieldInfo, FormFieldKind,
    NewFormFieldSpec,
};
pub use operations::{
    apply_image_overlay, apply_text_overlay, compress_pdf, images_to_pdf, merge_pdfs,
    reorder_or_extract_pages, rotate_pages, update_metadata, CompressResult, ImageOverlaySpec,
    PdfMetadataPatch, TextOverlaySpec,
};
pub use security::{decrypt_pdf, encrypt_pdf};
