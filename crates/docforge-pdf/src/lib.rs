pub mod cache;
pub mod engine;
pub mod operations;
pub mod security;

pub use cache::{CacheKey, CacheStats, PageRenderCache};
pub use engine::{PageSearchMatch, PdfDocumentMeta, PdfEngine};
pub use operations::{
    apply_image_overlay, apply_text_overlay, compress_pdf, images_to_pdf, merge_pdfs,
    reorder_or_extract_pages, rotate_pages, update_metadata, CompressResult, ImageOverlaySpec,
    PdfMetadataPatch, TextOverlaySpec,
};
pub use security::{decrypt_pdf, encrypt_pdf};
