use docforge_core::{DocForgeError, Result};
use image::ImageFormat;
use lopdf::{
    content::{Content, Operation},
    dictionary, Bookmark, Document, Object, ObjectId, Stream,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PdfMetadataPatch {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompressResult {
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub saved_percent: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextOverlaySpec {
    /// Номер страницы (1-based). Если `None` — применяется ко всем страницам (водяной знак/колонтитул).
    pub page: Option<u32>,
    pub text: String,
    /// Нормализованные координаты (0.0..1.0) от нижнего левого угла страницы.
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub font_size: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageOverlaySpec {
    /// Номер страницы (1-based). Если `None` — применяется ко всем страницам.
    pub page: Option<u32>,
    pub image_path: PathBuf,
    /// Нормализованные координаты и размер (0.0..1.0) относительно размеров страницы.
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub width_ratio: f32,
}

/// Объединяет несколько PDF-документов в один файл в заданном порядке.
pub fn merge_pdfs(inputs: &[PathBuf], output: &Path) -> Result<u32> {
    if inputs.len() < 2 {
        return Err(DocForgeError::InvalidArgument(
            "Для объединения нужно минимум 2 PDF-файла".into(),
        ));
    }

    let mut max_id = 1u32;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut merged = Document::with_version("1.5");

    for path in inputs {
        let mut doc = Document::load(path).map_err(|e| {
            DocForgeError::PdfEngine(format!("Не удалось открыть {}: {e}", path.display()))
        })?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        for (_, object_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(object_id) {
                documents_pages.insert(object_id, obj.to_owned());
            }
        }
        documents_objects.extend(doc.objects);
    }

    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    for (object_id, object) in documents_objects.iter() {
        match object.type_name().unwrap_or(b"") {
            b"Catalog" => {
                catalog_object = Some((
                    if let Some((id, _)) = catalog_object {
                        id
                    } else {
                        *object_id
                    },
                    object.clone(),
                ));
            }
            b"Pages" => {
                if let Ok(dictionary) = object.as_dict() {
                    let mut dictionary = dictionary.clone();
                    if let Some((_, ref existing)) = pages_object {
                        if let Ok(old_dict) = existing.as_dict() {
                            dictionary.extend(old_dict);
                        }
                    }
                    pages_object = Some((
                        if let Some((id, _)) = pages_object {
                            id
                        } else {
                            *object_id
                        },
                        Object::Dictionary(dictionary),
                    ));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                merged.objects.insert(*object_id, object.clone());
            }
        }
    }

    let (pages_id, pages_obj) = pages_object
        .ok_or_else(|| DocForgeError::PdfEngine("Не найден корневой объект Pages".into()))?;
    let (catalog_id, catalog_obj) = catalog_object
        .ok_or_else(|| DocForgeError::PdfEngine("Не найден корневой объект Catalog".into()))?;

    for (object_id, object) in documents_pages.iter() {
        if let Ok(dict) = object.as_dict() {
            let mut dict = dict.clone();
            dict.set("Parent", pages_id);
            merged.objects.insert(*object_id, Object::Dictionary(dict));
        }
    }

    if let Ok(dict) = pages_obj.as_dict() {
        let mut dict = dict.clone();
        dict.set("Count", documents_pages.len() as u32);
        dict.set(
            "Kids",
            documents_pages
                .keys()
                .map(|&id| Object::Reference(id))
                .collect::<Vec<_>>(),
        );
        merged.objects.insert(pages_id, Object::Dictionary(dict));
    }

    if let Ok(dict) = catalog_obj.as_dict() {
        let mut dict = dict.clone();
        dict.set("Pages", pages_id);
        dict.remove(b"Outlines");
        merged.objects.insert(catalog_id, Object::Dictionary(dict));
    }

    merged.trailer.set("Root", catalog_id);
    merged.max_id = merged.objects.len() as u32;
    merged.renumber_objects();
    merged.adjust_zero_pages();

    if let Some(n) = merged.build_outline() {
        if let Ok(Object::Dictionary(ref mut dict)) = merged.get_object_mut(catalog_id) {
            dict.set("Outlines", Object::Reference(n));
        }
    }

    let total_pages = merged.get_pages().len() as u32;
    merged.compress();
    merged
        .save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить объединённый PDF: {e}")))?;

    // Игнорируем неиспользуемый Bookmark-импорт предупреждением
    let _ = std::marker::PhantomData::<Bookmark>;
    Ok(total_pages)
}

/// Извлекает, удаляет или переупорядочивает страницы PDF согласно списку `page_order_1based`.
pub fn reorder_or_extract_pages(
    input: &Path,
    output: &Path,
    page_order_1based: &[u32],
) -> Result<u32> {
    if page_order_1based.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Список страниц не может быть пустым".into(),
        ));
    }

    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();
    let total = pages.len() as u32;

    let mut new_kids: Vec<Object> = Vec::with_capacity(page_order_1based.len());
    for &p in page_order_1based {
        let page_id = pages.get(&p).ok_or_else(|| {
            DocForgeError::InvalidArgument(format!(
                "Страница {p} вне диапазона (всего страниц: {total})"
            ))
        })?;
        new_kids.push(Object::Reference(*page_id));
    }

    // Находим корневой Pages-словарь через Catalog
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| DocForgeError::PdfEngine(format!("Повреждённый каталог PDF: {e}")))?;
    let pages_id = doc
        .get_dictionary(catalog_id)
        .and_then(|d| d.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не найден словарь Pages: {e}")))?;

    // Обновляем Parent у выбранных страниц на корневой Pages
    for obj in &new_kids {
        if let Ok(pid) = obj.as_reference() {
            if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(pid) {
                page_dict.set("Parent", pages_id);
            }
        }
    }

    if let Ok(Object::Dictionary(ref mut pages_dict)) = doc.get_object_mut(pages_id) {
        pages_dict.set("Count", new_kids.len() as i64);
        pages_dict.set("Kids", new_kids);
    }

    doc.prune_objects();
    doc.renumber_objects();
    doc.compress();
    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF: {e}")))?;

    Ok(page_order_1based.len() as u32)
}

/// Поворачивает указанные страницы (1-based) на угол, кратный 90°. Если список пуст — поворачивает все.
pub fn rotate_pages(
    input: &Path,
    output: &Path,
    pages_1based: &[u32],
    delta_degrees: i32,
) -> Result<()> {
    if delta_degrees % 90 != 0 {
        return Err(DocForgeError::InvalidArgument(
            "Угол поворота должен быть кратен 90 градусам".into(),
        ));
    }

    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();

    let target_ids: Vec<ObjectId> = if pages_1based.is_empty() {
        pages.values().copied().collect()
    } else {
        let mut ids = Vec::with_capacity(pages_1based.len());
        for &p in pages_1based {
            let id = pages.get(&p).ok_or_else(|| {
                DocForgeError::InvalidArgument(format!("Страница {p} не найдена"))
            })?;
            ids.push(*id);
        }
        ids
    };

    for page_id in target_ids {
        if let Ok(Object::Dictionary(ref mut dict)) = doc.get_object_mut(page_id) {
            let current = dict
                .get(b"Rotate")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0) as i32;
            let next = (current + delta_degrees).rem_euclid(360);
            dict.set("Rotate", next as i64);
        }
    }

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF: {e}")))?;
    Ok(())
}

/// Оптимизирует и сжимает потоки PDF, удаляя неиспользуемые объекты.
pub fn compress_pdf(input: &Path, output: &Path) -> Result<CompressResult> {
    let before_bytes = std::fs::metadata(input)?.len();
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;

    doc.prune_objects();
    doc.delete_zero_length_streams();
    doc.renumber_objects();
    doc.compress();
    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить сжатый PDF: {e}")))?;

    let after_bytes = std::fs::metadata(output)?.len();
    let saved_percent = if before_bytes > 0 && after_bytes < before_bytes {
        ((before_bytes - after_bytes) as f32 / before_bytes as f32) * 100.0
    } else {
        0.0
    };

    Ok(CompressResult {
        before_bytes,
        after_bytes,
        saved_percent,
    })
}

/// Обновляет метаданные PDF (Title, Author, Subject, Keywords).
pub fn update_metadata(input: &Path, output: &Path, patch: &PdfMetadataPatch) -> Result<()> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;

    let info_id = match doc.trailer.get(b"Info").and_then(Object::as_reference) {
        Ok(id) => id,
        Err(_) => {
            let id = doc.add_object(dictionary! {});
            doc.trailer.set("Info", id);
            id
        }
    };

    if let Ok(Object::Dictionary(ref mut info)) = doc.get_object_mut(info_id) {
        if let Some(ref v) = patch.title {
            info.set("Title", Object::string_literal(v.clone()));
        }
        if let Some(ref v) = patch.author {
            info.set("Author", Object::string_literal(v.clone()));
        }
        if let Some(ref v) = patch.subject {
            info.set("Subject", Object::string_literal(v.clone()));
        }
        if let Some(ref v) = patch.keywords {
            info.set("Keywords", Object::string_literal(v.clone()));
        }
    }

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить метаданные: {e}")))?;
    Ok(())
}

/// Накладывает текстовый оверлей (штамп/водяной знак) на одну или все страницы PDF.
pub fn apply_text_overlay(input: &Path, output: &Path, spec: &TextOverlaySpec) -> Result<()> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();

    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica-Bold",
    });

    let targets: Vec<ObjectId> = match spec.page {
        Some(p) => vec![*pages.get(&p).ok_or_else(|| {
            DocForgeError::InvalidArgument(format!("Страница {p} не найдена"))
        })?],
        None => pages.values().copied().collect(),
    };

    for page_id in targets {
        let (pw, ph) = page_dimensions(&doc, page_id);
        let x = (spec.x_ratio.clamp(0.0, 1.0) * pw) as f32;
        let y = (spec.y_ratio.clamp(0.0, 1.0) * ph) as f32;

        // Регистрируем шрифт F_DF в ресурсах страницы
        attach_font_to_page(&mut doc, page_id, "F_DF", font_id);

        let overlay_ops = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new("BT", vec![]),
                Operation::new("rg", vec![0.15.into(), 0.35.into(), 0.85.into()]),
                Operation::new("Tf", vec!["F_DF".into(), spec.font_size.max(6.0).into()]),
                Operation::new("Td", vec![x.into(), y.into()]),
                Operation::new("Tj", vec![Object::string_literal(spec.text.clone())]),
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ],
        };
        let encoded = overlay_ops.encode().map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
        let stream_id = doc.add_object(Stream::new(dictionary! {}, encoded));
        append_content_stream(&mut doc, page_id, stream_id)?;
    }

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF: {e}")))?;
    Ok(())
}

/// Накладывает изображение (подпись, печать, логотип) на одну или все страницы PDF.
pub fn apply_image_overlay(input: &Path, output: &Path, spec: &ImageOverlaySpec) -> Result<()> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();

    let img = image::open(&spec.image_path).map_err(|e| {
        DocForgeError::InvalidArgument(format!(
            "Не удалось открыть изображение {}: {e}",
            spec.image_path.display()
        ))
    })?;
    let (img_w, img_h) = (img.width(), img.height());
    let mut jpeg_buf = Cursor::new(Vec::new());
    img.to_rgb8()
        .write_to(&mut jpeg_buf, ImageFormat::Jpeg)
        .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;

    let xobj_id = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => img_w as i64,
            "Height" => img_h as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "Filter" => "DCTDecode",
        },
        jpeg_buf.into_inner(),
    ));

    let targets: Vec<ObjectId> = match spec.page {
        Some(p) => vec![*pages.get(&p).ok_or_else(|| {
            DocForgeError::InvalidArgument(format!("Страница {p} не найдена"))
        })?],
        None => pages.values().copied().collect(),
    };

    for page_id in targets {
        let (pw, ph) = page_dimensions(&doc, page_id);
        let draw_w = spec.width_ratio.clamp(0.05, 1.0) * pw;
        let aspect = img_h as f32 / img_w.max(1) as f32;
        let draw_h = draw_w * aspect;
        let x = spec.x_ratio.clamp(0.0, 1.0) * pw;
        let y = spec.y_ratio.clamp(0.0, 1.0) * ph;

        attach_xobject_to_page(&mut doc, page_id, "Im_DF", xobj_id);

        let ops = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        draw_w.into(),
                        0.into(),
                        0.into(),
                        draw_h.into(),
                        x.into(),
                        y.into(),
                    ],
                ),
                Operation::new("Do", vec!["Im_DF".into()]),
                Operation::new("Q", vec![]),
            ],
        };
        let encoded = ops.encode().map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
        let stream_id = doc.add_object(Stream::new(dictionary! {}, encoded));
        append_content_stream(&mut doc, page_id, stream_id)?;
    }

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF: {e}")))?;
    Ok(())
}

/// Собирает один или несколько файлов изображений в многостраничный PDF (100% нативно, MIT).
pub fn images_to_pdf(images: &[PathBuf], output: &Path) -> Result<u32> {
    if images.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Нужно выбрать хотя бы одно изображение".into(),
        ));
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::with_capacity(images.len());

    for (idx, path) in images.iter().enumerate() {
        let img = image::open(path).map_err(|e| {
            DocForgeError::InvalidArgument(format!("Не удалось открыть {}: {e}", path.display()))
        })?;
        let (w, h) = (img.width(), img.height());
        let mut jpeg_buf = Cursor::new(Vec::new());
        img.to_rgb8()
            .write_to(&mut jpeg_buf, ImageFormat::Jpeg)
            .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;

        // Масштабируем страницу под изображение в пунктах PDF (72 DPI эквивалент, ограниченный A4-пропорцией)
        let page_w = (w as f32 * 0.75).max(144.0);
        let page_h = (h as f32 * 0.75).max(144.0);

        let img_name = format!("Im{idx}");
        let img_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w as i64,
                "Height" => h as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg_buf.into_inner(),
        ));

        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! {
                img_name.clone() => img_id,
            },
        });

        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        page_w.into(),
                        0.into(),
                        0.into(),
                        page_h.into(),
                        0.into(),
                        0.into(),
                    ],
                ),
                Operation::new("Do", vec![img_name.into()]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(
            dictionary! {},
            content.encode().unwrap_or_default(),
        ));

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), page_w.into(), page_h.into()],
        });
        kids.push(page_id.into());
    }

    let count = kids.len() as u32;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count as i64,
        }),
    );

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();
    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось создать PDF из изображений: {e}")))?;

    Ok(count)
}

fn page_dimensions(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    if let Ok(dict) = doc.get_dictionary(page_id) {
        if let Ok(Object::Array(arr)) = dict.get(b"MediaBox") {
            if arr.len() == 4 {
                let to_f = |o: &Object| match o {
                    Object::Integer(i) => *i as f32,
                    Object::Real(f) => *f,
                    _ => 0.0,
                };
                let w = (to_f(&arr[2]) - to_f(&arr[0])).abs();
                let h = (to_f(&arr[3]) - to_f(&arr[1])).abs();
                if w > 0.0 && h > 0.0 {
                    return (w, h);
                }
            }
        }
    }
    (595.0, 842.0)
}

fn attach_font_to_page(doc: &mut Document, page_id: ObjectId, name: &str, font_id: ObjectId) {
    let existing_res = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Resources").ok())
        .cloned();

    let mut res_dict = match existing_res {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(rid)) => doc
            .get_dictionary(rid)
            .cloned()
            .unwrap_or_else(|_| dictionary! {}),
        _ => dictionary! {},
    };

    let mut font_dict = match res_dict.get(b"Font").ok().cloned() {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(fid)) => doc
            .get_dictionary(fid)
            .cloned()
            .unwrap_or_else(|_| dictionary! {}),
        _ => dictionary! {},
    };

    font_dict.set(name, font_id);
    res_dict.set("Font", Object::Dictionary(font_dict));

    if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
        page_dict.set("Resources", Object::Dictionary(res_dict));
    }
}

fn attach_xobject_to_page(doc: &mut Document, page_id: ObjectId, name: &str, xobj_id: ObjectId) {
    let existing_res = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Resources").ok())
        .cloned();

    let mut res_dict = match existing_res {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(rid)) => doc
            .get_dictionary(rid)
            .cloned()
            .unwrap_or_else(|_| dictionary! {}),
        _ => dictionary! {},
    };

    let mut xobj_dict = match res_dict.get(b"XObject").ok().cloned() {
        Some(Object::Dictionary(d)) => d,
        Some(Object::Reference(xid)) => doc
            .get_dictionary(xid)
            .cloned()
            .unwrap_or_else(|_| dictionary! {}),
        _ => dictionary! {},
    };

    xobj_dict.set(name, xobj_id);
    res_dict.set("XObject", Object::Dictionary(xobj_dict));

    if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
        page_dict.set("Resources", Object::Dictionary(res_dict));
    }
}

fn append_content_stream(doc: &mut Document, page_id: ObjectId, stream_id: ObjectId) -> Result<()> {
    let existing = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Contents").ok())
        .cloned();

    let updated = match existing {
        Some(Object::Reference(cid)) => Object::Array(vec![Object::Reference(cid), Object::Reference(stream_id)]),
        Some(Object::Array(mut arr)) => {
            arr.push(Object::Reference(stream_id));
            Object::Array(arr)
        }
        _ => Object::Reference(stream_id),
    };

    if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
        page_dict.set("Contents", updated);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PdfEngine;
    use docforge_tools::ToolRegistry;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    #[test]
    fn merges_extracts_rotates_compresses_and_overlays_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let pdf_a = dir.path().join("a.pdf");
        let pdf_b = dir.path().join("b.pdf");
        let merged = dir.path().join("merged.pdf");
        let extracted = dir.path().join("extracted.pdf");
        let rotated = dir.path().join("rotated.pdf");
        let overlaid = dir.path().join("overlaid.pdf");
        let compressed = dir.path().join("compressed.pdf");

        PdfEngine::generate_benchmark_pdf(&pdf_a, 2).unwrap();
        PdfEngine::generate_benchmark_pdf(&pdf_b, 3).unwrap();

        let count = merge_pdfs(&[pdf_a, pdf_b], &merged).unwrap();
        assert_eq!(count, 5);

        // Извлекаем в обратном порядке страницы 5, 1, 3
        let ext_count = reorder_or_extract_pages(&merged, &extracted, &[5, 1, 3]).unwrap();
        assert_eq!(ext_count, 3);

        rotate_pages(&extracted, &rotated, &[1, 2], 90).unwrap();

        apply_text_overlay(
            &rotated,
            &overlaid,
            &TextOverlaySpec {
                page: None,
                text: "CONFIDENTIAL".into(),
                x_ratio: 0.1,
                y_ratio: 0.9,
                font_size: 18.0,
            },
        )
        .unwrap();

        let comp = compress_pdf(&overlaid, &compressed).unwrap();
        assert!(comp.after_bytes > 0);

        let engine = PdfEngine::new(ToolRegistry::new());
        let meta = engine.inspect(&compressed).unwrap();
        assert_eq!(meta.page_count, 3);
    }

    #[test]
    fn creates_multipage_pdf_from_images() {
        let dir = tempfile::tempdir().unwrap();
        let img1 = dir.path().join("1.png");
        let img2 = dir.path().join("2.jpg");
        let out = dir.path().join("album.pdf");

        RgbaImage::from_pixel(120, 80, Rgba([255, 0, 0, 255]))
            .save_with_format(&img1, ImageFormat::Png)
            .unwrap();
        RgbImage::from_pixel(100, 140, Rgb([0, 128, 255]))
            .save_with_format(&img2, ImageFormat::Jpeg)
            .unwrap();

        let pages = images_to_pdf(&[img1, img2], &out).unwrap();
        assert_eq!(pages, 2);

        let engine = PdfEngine::new(ToolRegistry::new());
        let meta = engine.inspect(&out).unwrap();
        assert_eq!(meta.page_count, 2);
    }
}
