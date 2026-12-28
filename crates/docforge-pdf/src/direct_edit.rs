use docforge_core::{DocForgeError, Result};
use lopdf::{
    content::{Content, Operation},
    dictionary, Document, Object, ObjectId, Stream,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageObjectInfo {
    pub index: usize,
    pub kind: String, // "text" | "image" | "path" | "other"
    pub text: Option<String>,
    /// Нормализованный bounding box (0.0..1.0) в координатах PDF (снизу-влево).
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub width_ratio: f32,
    pub height_ratio: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactReplaceSpec {
    pub page_1based: u32,
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub width_ratio: f32,
    pub height_ratio: f32,
    pub replacement_text: String,
    pub font_size: f32,
}

/// Прямой поиск и замена текста внутри потоков содержимого PDF (`Tj` / `TJ` операторы).
pub fn replace_pdf_text(
    input: &Path,
    output: &Path,
    page_1based: Option<u32>,
    find: &str,
    replace: &str,
) -> Result<usize> {
    if find.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Строка поиска для замены не может быть пустой".into(),
        ));
    }

    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();

    let target_pages: Vec<ObjectId> = match page_1based {
        Some(p) => vec![*pages.get(&p).ok_or_else(|| {
            DocForgeError::InvalidArgument(format!("Страница {p} не найдена"))
        })?],
        None => pages.values().copied().collect(),
    };

    let mut total_replacements = 0usize;

    for page_id in target_pages {
        let Ok(raw_bytes) = doc.get_page_content(page_id) else {
            continue;
        };
        let Ok(mut content) = Content::decode(&raw_bytes) else {
            continue;
        };

        let mut modified = false;
        for op in &mut content.operations {
            match op.operator.as_str() {
                "Tj" => {
                    if let Some(Object::String(bytes, fmt)) = op.operands.first_mut() {
                        let s = String::from_utf8_lossy(bytes).into_owned();
                        if s.contains(find) {
                            let count = s.matches(find).count();
                            let replaced = s.replace(find, replace);
                            *bytes = replaced.into_bytes();
                            let _ = fmt;
                            total_replacements += count;
                            modified = true;
                        }
                    }
                }
                "TJ" => {
                    if let Some(Object::Array(items)) = op.operands.first_mut() {
                        for item in items.iter_mut() {
                            if let Object::String(bytes, _) = item {
                                let s = String::from_utf8_lossy(bytes).into_owned();
                                if s.contains(find) {
                                    let count = s.matches(find).count();
                                    let replaced = s.replace(find, replace);
                                    *bytes = replaced.into_bytes();
                                    total_replacements += count;
                                    modified = true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if modified {
            let encoded = content
                .encode()
                .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
            let new_stream_id = doc.add_object(Stream::new(dictionary! {}, encoded));
            if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
                page_dict.set("Contents", Object::Reference(new_stream_id));
            }
        }
    }

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF: {e}")))?;

    Ok(total_replacements)
}

/// Перекрывает выбранный блок (белой маской) и записывает новый текст в точную область (работает даже с subset-шрифтами).
pub fn redact_and_replace_box(
    input: &Path,
    output: &Path,
    spec: &RedactReplaceSpec,
) -> Result<()> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();
    let page_id = *pages.get(&spec.page_1based).ok_or_else(|| {
        DocForgeError::InvalidArgument(format!("Страница {} не найдена", spec.page_1based))
    })?;

    let (pw, ph) = page_dimensions(&doc, page_id);
    let x = spec.x_ratio.clamp(0.0, 1.0) * pw;
    let y = spec.y_ratio.clamp(0.0, 1.0) * ph;
    let w = (spec.width_ratio.clamp(0.01, 1.0) * pw).max(10.0);
    let h = (spec.height_ratio.clamp(0.01, 1.0) * ph).max(10.0);

    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    attach_font(&mut doc, page_id, "F_EDIT", font_id);

    let mut ops = vec![
        Operation::new("q", vec![]),
        // Белая маска поверх исходного блока
        Operation::new("rg", vec![1.0.into(), 1.0.into(), 1.0.into()]),
        Operation::new("re", vec![x.into(), y.into(), w.into(), h.into()]),
        Operation::new("f", vec![]),
    ];

    if !spec.replacement_text.is_empty() {
        let font_size = spec.font_size.clamp(6.0, 72.0);
        ops.extend([
            Operation::new("BT", vec![]),
            Operation::new("rg", vec![0.05.into(), 0.05.into(), 0.08.into()]),
            Operation::new("Tf", vec!["F_EDIT".into(), font_size.into()]),
            Operation::new("Td", vec![(x + 2.0).into(), (y + 3.0).into()]),
            Operation::new("Tj", vec![Object::string_literal(spec.replacement_text.clone())]),
            Operation::new("ET", vec![]),
        ]);
    }
    ops.push(Operation::new("Q", vec![]));

    let content = Content { operations: ops };
    let encoded = content
        .encode()
        .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;
    let stream_id = doc.add_object(Stream::new(dictionary! {}, encoded));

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

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF: {e}")))?;
    Ok(())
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

fn attach_font(doc: &mut Document, page_id: ObjectId, name: &str, font_id: ObjectId) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PdfEngine;

    #[test]
    fn replaces_existing_pdf_text_and_redacts_box() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.pdf");
        let replaced = dir.path().join("replaced.pdf");
        let redacted = dir.path().join("redacted.pdf");

        PdfEngine::generate_benchmark_pdf(&src, 2).unwrap();
        let count = replace_pdf_text(&src, &replaced, None, "Benchmark", "Edited").unwrap();
        assert_eq!(count, 2);

        // Повторный поиск старого слова должен дать 0 замен
        let count2 = replace_pdf_text(&replaced, &redacted, None, "Benchmark", "X").unwrap();
        assert_eq!(count2, 0);

        redact_and_replace_box(
            &replaced,
            &redacted,
            &RedactReplaceSpec {
                page_1based: 1,
                x_ratio: 0.1,
                y_ratio: 0.8,
                width_ratio: 0.4,
                height_ratio: 0.08,
                replacement_text: "Updated Header".into(),
                font_size: 16.0,
            },
        )
        .unwrap();
        assert!(std::fs::metadata(&redacted).unwrap().len() > 0);
    }
}
