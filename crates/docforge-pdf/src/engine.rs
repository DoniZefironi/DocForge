use crate::cache::{CacheKey, CacheStats, PageRenderCache};
use crate::direct_edit::PageObjectInfo;
use docforge_core::{DocForgeError, FormatId, Result};
use docforge_tools::{ExternalToolKind, ToolRegistry};
use image::ImageFormat;
use lopdf::{content::Content, content::Operation, dictionary, Document, Object, Stream};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfDocumentMeta {
    pub path: String,
    pub page_count: u32,
    pub file_size_bytes: u64,
    pub pdf_version: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageSearchMatch {
    pub page_1based: u32,
    pub snippet: String,
    pub occurrences: usize,
}

#[derive(Clone)]
pub struct PdfEngine {
    cache: PageRenderCache,
    tools: ToolRegistry,
}

impl PdfEngine {
    pub fn new(tools: ToolRegistry) -> Self {
        // По умолчанию лимит 128 МБ RAM под кэш отрендеренных страниц
        Self {
            cache: PageRenderCache::new(256, 128 * 1024 * 1024),
            tools,
        }
    }

    pub fn cache_stats(&self) -> CacheStats {
        self.cache.stats()
    }

    pub fn invalidate_cache(&self, path: &Path) {
        self.cache.invalidate_doc(&path.display().to_string());
    }

    /// Быстрое чтение метаданных PDF (структура/количество страниц/Info без декодирования картинок).
    pub fn inspect(&self, path: &Path) -> Result<PdfDocumentMeta> {
        let meta = std::fs::metadata(path)?;
        let doc = Document::load(path).map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
        let page_count = doc.get_pages().len() as u32;

        let read_info_str = |key: &[u8]| -> Option<String> {
            let info_id = doc.trailer.get(b"Info").ok()?.as_reference().ok()?;
            let info = doc.get_dictionary(info_id).ok()?;
            match info.get(key).ok()? {
                Object::String(bytes, _) => {
                    let s = String::from_utf8_lossy(bytes).trim().to_string();
                    if s.is_empty() { None } else { Some(s) }
                }
                _ => None,
            }
        };

        Ok(PdfDocumentMeta {
            path: path.display().to_string(),
            page_count,
            file_size_bytes: meta.len(),
            pdf_version: doc.version.clone(),
            title: read_info_str(b"Title"),
            author: read_info_str(b"Author"),
            subject: read_info_str(b"Subject"),
            keywords: read_info_str(b"Keywords"),
        })
    }

    /// Извлекает текст со всех страниц PDF через PDFium.
    pub fn extract_all_text(&self, path: &Path) -> Result<Vec<String>> {
        let pdfium = self.bind_pdfium()?;
        let doc = pdfium
            .load_pdf_from_file(path, None)
            .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF через PDFium: {e}")))?;

        let mut pages_text = Vec::with_capacity(doc.pages().len() as usize);
        for page in doc.pages().iter() {
            let text = page
                .text()
                .map(|t| t.all())
                .unwrap_or_default();
            pages_text.push(text);
        }
        Ok(pages_text)
    }

    /// Ищет подстроку (без учёта регистра) по всем страницам PDF.
    pub fn search_text(&self, path: &Path, query: &str) -> Result<Vec<PageSearchMatch>> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Ok(Vec::new());
        }

        let pages = self.extract_all_text(path)?;
        let mut matches = Vec::new();

        for (idx, text) in pages.into_iter().enumerate() {
            let lower = text.to_lowercase();
            let count = lower.matches(&q).count();
            if count > 0 {
                let snippet = lower
                    .find(&q)
                    .map(|byte_pos| {
                        let start = text
                            .char_indices()
                            .map(|(i, _)| i)
                            .take_while(|&i| i <= byte_pos.saturating_sub(40))
                            .last()
                            .unwrap_or(0);
                        let end = text
                            .char_indices()
                            .map(|(i, _)| i)
                            .find(|&i| i >= (byte_pos + q.len() + 60).min(text.len()))
                            .unwrap_or(text.len());
                        text[start..end].replace(['\r', '\n'], " ").trim().to_string()
                    })
                    .unwrap_or_default();

                matches.push(PageSearchMatch {
                    page_1based: (idx + 1) as u32,
                    snippet,
                    occurrences: count,
                });
            }
        }

        Ok(matches)
    }

    /// Инспектирует текстовые и графические объекты на странице через объектное API PDFium.
    pub fn inspect_page_objects(&self, path: &Path, page_1based: u32) -> Result<Vec<PageObjectInfo>> {
        let pdfium = self.bind_pdfium()?;
        let doc = pdfium
            .load_pdf_from_file(path, None)
            .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF через PDFium: {e}")))?;

        let idx = page_1based
            .checked_sub(1)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| DocForgeError::InvalidArgument(format!("Некорректный номер страницы: {page_1based}")))?;

        let page = doc
            .pages()
            .get(idx)
            .map_err(|e| DocForgeError::PdfEngine(format!("Страница {page_1based} не найдена: {e}")))?;

        let pw = page.width().value.max(1.0);
        let ph = page.height().value.max(1.0);
        let mut out = Vec::new();

        for (i, obj) in page.objects().iter().enumerate() {
            let Ok(bounds) = obj.bounds() else {
                continue;
            };
            let (kind, text) = if let Some(t) = obj.as_text_object() {
                let txt = t.text();
                if txt.trim().is_empty() {
                    continue;
                }
                ("text".to_string(), Some(txt))
            } else if obj.as_image_object().is_some() {
                ("image".to_string(), None)
            } else {
                continue;
            };

            out.push(PageObjectInfo {
                index: i,
                kind,
                text,
                x_ratio: (bounds.left().value / pw).clamp(0.0, 1.0),
                y_ratio: (bounds.bottom().value / ph).clamp(0.0, 1.0),
                width_ratio: ((bounds.right().value - bounds.left().value).abs() / pw).clamp(0.01, 1.0),
                height_ratio: ((bounds.top().value - bounds.bottom().value).abs() / ph).clamp(0.01, 1.0),
            });
        }

        Ok(out)
    }

    /// Экспортирует страницы PDF в изображения (PNG/JPG/WEBP).
    pub fn export_pages_to_images(
        &self,
        path: &Path,
        output_dir: &Path,
        target_format: FormatId,
        target_width: u32,
        pages_1based: Option<&[u32]>,
    ) -> Result<Vec<PathBuf>> {
        let img_fmt = match target_format {
            FormatId::Png => ImageFormat::Png,
            FormatId::Jpg => ImageFormat::Jpeg,
            FormatId::Webp => ImageFormat::WebP,
            FormatId::Bmp => ImageFormat::Bmp,
            FormatId::Tiff => ImageFormat::Tiff,
            other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
        };

        std::fs::create_dir_all(output_dir)?;
        let pdfium = self.bind_pdfium()?;
        let doc = pdfium
            .load_pdf_from_file(path, None)
            .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF через PDFium: {e}")))?;

        let total = doc.pages().len() as u32;
        let selected: Vec<u32> = match pages_1based {
            Some(list) if !list.is_empty() => list.to_vec(),
            _ => (1..=total).collect(),
        };

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("page");
        let config = PdfRenderConfig::new().set_target_width(target_width.clamp(120, 4096) as i32);

        let mut produced = Vec::with_capacity(selected.len());
        for page_num in selected {
            if page_num == 0 || page_num > total {
                continue;
            }
            let page = doc
                .pages()
                .get((page_num - 1) as u16)
                .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
            let bitmap = page
                .render_with_config(&config)
                .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;

            let out_file = output_dir.join(format!(
                "{stem}_p{:04}.{}",
                page_num,
                target_format.extension()
            ));
            let dyn_img = bitmap.as_image();
            if target_format == FormatId::Jpg {
                dyn_img
                    .to_rgb8()
                    .save_with_format(&out_file, img_fmt)
                    .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
            } else {
                dyn_img
                    .save_with_format(&out_file, img_fmt)
                    .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
            }
            produced.push(out_file);
        }

        Ok(produced)
    }

    /// Рендерит одну страницу PDF в PNG через PDFium с кэшированием в LRU-кэше.
    pub fn render_page_png(
        &self,
        path: &Path,
        page_index: u32,
        target_width: u32,
    ) -> Result<Arc<Vec<u8>>> {
        let clamped_width = target_width.clamp(120, 4096);
        let key = CacheKey {
            doc_path: path.display().to_string(),
            page_index,
            target_width: clamped_width,
        };

        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }

        let pdfium = self.bind_pdfium()?;
        let doc = pdfium
            .load_pdf_from_file(path, None)
            .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF через PDFium: {e}")))?;

        let idx = u16::try_from(page_index).map_err(|_| {
            DocForgeError::InvalidArgument(format!("Слишком большой номер страницы: {page_index}"))
        })?;

        let page = doc
            .pages()
            .get(idx)
            .map_err(|e| DocForgeError::PdfEngine(format!("Страница {page_index} не найдена: {e}")))?;

        let config = PdfRenderConfig::new().set_target_width(clamped_width as i32);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|e| DocForgeError::PdfEngine(format!("Ошибка рендера страницы: {e}")))?;

        let mut png_buf = Cursor::new(Vec::new());
        bitmap
            .as_image()
            .write_to(&mut png_buf, ImageFormat::Png)
            .map_err(|e| DocForgeError::PdfEngine(format!("Ошибка кодирования PNG: {e}")))?;

        Ok(self.cache.insert(key, png_buf.into_inner()))
    }

    /// Генерирует синтетический многостраничный PDF (используется для PoC-проверки на 500+ страниц).
    pub fn generate_benchmark_pdf(output: &Path, pages: u32) -> Result<()> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });

        let mut kids = Vec::with_capacity(pages as usize);
        for i in 1..=pages {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 24.into()]),
                    Operation::new("Td", vec![72.into(), 720.into()]),
                    Operation::new("Tj", vec![Object::string_literal(format!("DocForge Benchmark Page {i}/{pages}"))]),
                    Operation::new("ET", vec![]),
                ],
            };
            let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap_or_default()));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "Contents" => content_id,
                "Resources" => resources_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            });
            kids.push(page_id.into());
        }

        let pages_dict = dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => pages as i64,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.compress();
        doc.save(output)
            .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить тестовый PDF: {e}")))?;
        Ok(())
    }

    fn bind_pdfium(&self) -> Result<Pdfium> {
        let info = self.tools.detect(ExternalToolKind::Pdfium);
        let bindings = if let Some(path) = info.path {
            Pdfium::bind_to_library(&path).map_err(|e| {
                DocForgeError::PdfEngine(format!(
                    "Не удалось загрузить pdfium.dll по пути {}: {e}",
                    path.display()
                ))
            })?
        } else {
            Pdfium::bind_to_system_library().map_err(|_| DocForgeError::ExternalToolMissing {
                tool: "PDFium".to_string(),
                hint: info.install_hint,
            })?
        };
        Ok(Pdfium::new(bindings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn generates_and_inspects_500_page_pdf_quickly() {
        let dir = tempfile::tempdir().unwrap();
        let pdf_path = dir.path().join("bench_500.pdf");

        PdfEngine::generate_benchmark_pdf(&pdf_path, 500).unwrap();

        let engine = PdfEngine::new(ToolRegistry::new());
        let t0 = Instant::now();
        let meta = engine.inspect(&pdf_path).unwrap();
        let elapsed = t0.elapsed();

        assert_eq!(meta.page_count, 500);
        assert!(meta.file_size_bytes > 0);
        assert!(elapsed.as_secs() < 5, "Inspect 500-page PDF took too long: {elapsed:?}");

        // Если pdfium.dll присутствует (Этап 0 PoC), проверяем реальный рендер и LRU-кэш
        let manifest_vendor = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("vendor")
            .join("pdfium")
            .join("bin")
            .join("pdfium.dll");
        if manifest_vendor.exists() {
            let tools = ToolRegistry::new().with_custom_path(ExternalToolKind::Pdfium, manifest_vendor);
            let pdfium_engine = PdfEngine::new(tools);

            let t_first = Instant::now();
            let png = pdfium_engine.render_page_png(&pdf_path, 0, 800).unwrap();
            let first_ms = t_first.elapsed();

            // Проверка PNG magic header
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

            let t_cached = Instant::now();
            let png_cached = pdfium_engine.render_page_png(&pdf_path, 0, 800).unwrap();
            let cached_ms = t_cached.elapsed();

            assert_eq!(png.len(), png_cached.len());
            assert_eq!(pdfium_engine.cache_stats().entries, 1);
            eprintln!("PoC 500p PDF: inspect={elapsed:?}, first_render={first_ms:?}, cached_render={cached_ms:?}, png_bytes={}", png.len());
        }
    }
}
