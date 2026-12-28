use docforge_core::{DocForgeError, Result};
use lopdf::{dictionary, Document, Object, ObjectId, StringFormat};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormFieldKind {
    Text,
    Checkbox,
    Choice,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormFieldInfo {
    pub name: String,
    pub kind: FormFieldKind,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewFormFieldSpec {
    pub page_1based: u32,
    pub name: String,
    pub kind: FormFieldKind,
    pub default_value: String,
    /// Нормализованные координаты (0.0..1.0) от нижнего левого угла страницы.
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub width_ratio: f32,
    pub height_ratio: f32,
}

/// Читает все интерактивные поля AcroForm из PDF-документа.
pub fn list_form_fields(input: &Path) -> Result<Vec<FormFieldInfo>> {
    let doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;

    let field_ids = collect_acroform_field_ids(&doc);
    let mut fields = Vec::new();

    for fid in field_ids {
        if let Ok(dict) = doc.get_dictionary(fid) {
            let name = read_pdf_string(dict.get(b"T").ok()).unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let kind = match dict.get(b"FT").ok().and_then(|o| o.as_name().ok()) {
                Some(b"Tx") => FormFieldKind::Text,
                Some(b"Btn") => FormFieldKind::Checkbox,
                Some(b"Ch") => FormFieldKind::Choice,
                _ => FormFieldKind::Other,
            };
            let value = match dict.get(b"V").ok() {
                Some(Object::Name(n)) => String::from_utf8_lossy(n).into_owned(),
                other => read_pdf_string(other).unwrap_or_default(),
            };
            fields.push(FormFieldInfo { name, kind, value });
        }
    }

    Ok(fields)
}

/// Заполняет существующие поля AcroForm по карте `имя_поля -> значение` и сохраняет PDF.
pub fn fill_form_fields(
    input: &Path,
    output: &Path,
    values: &HashMap<String, String>,
) -> Result<usize> {
    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;

    let field_ids = collect_acroform_field_ids(&doc);
    let mut updated = 0usize;

    for fid in field_ids {
        let field_name = doc
            .get_dictionary(fid)
            .ok()
            .and_then(|d| read_pdf_string(d.get(b"T").ok()));

        if let Some(name) = field_name {
            if let Some(new_val) = values.get(&name) {
                if let Ok(Object::Dictionary(ref mut dict)) = doc.get_object_mut(fid) {
                    let is_btn = dict
                        .get(b"FT")
                        .ok()
                        .and_then(|o| o.as_name().ok())
                        == Some(b"Btn");
                    if is_btn {
                        let checked = matches!(
                            new_val.to_ascii_lowercase().as_str(),
                            "true" | "1" | "yes" | "on" | "да"
                        );
                        let state = if checked { "Yes" } else { "Off" };
                        dict.set("V", Object::Name(state.as_bytes().to_vec()));
                        dict.set("AS", Object::Name(state.as_bytes().to_vec()));
                    } else {
                        dict.set(
                            "V",
                            Object::String(new_val.as_bytes().to_vec(), StringFormat::Literal),
                        );
                    }
                    // Сбрасываем кэш внешнего вида, чтобы просмотрщики перерисовали новое значение
                    dict.remove(b"AP");
                    updated += 1;
                }
            }
        }
    }

    ensure_need_appearances(&mut doc);
    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить форму PDF: {e}")))?;

    Ok(updated)
}

/// Добавляет новое интерактивное поле AcroForm (текстовое поле или чекбокс) на указанную страницу.
pub fn add_form_field(input: &Path, output: &Path, spec: &NewFormFieldSpec) -> Result<()> {
    if spec.name.trim().is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Имя поля формы не может быть пустым".into(),
        ));
    }

    let mut doc = Document::load(input)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось открыть PDF: {e}")))?;
    let pages = doc.get_pages();
    let page_id = *pages.get(&spec.page_1based).ok_or_else(|| {
        DocForgeError::InvalidArgument(format!("Страница {} не найдена", spec.page_1based))
    })?;

    let (pw, ph) = page_dimensions(&doc, page_id);
    let x1 = spec.x_ratio.clamp(0.0, 0.95) * pw;
    let y1 = spec.y_ratio.clamp(0.0, 0.95) * ph;
    let x2 = (x1 + spec.width_ratio.clamp(0.03, 0.9) * pw).min(pw);
    let y2 = (y1 + spec.height_ratio.clamp(0.02, 0.4) * ph).min(ph);

    let (ft, val_obj, da) = match spec.kind {
        FormFieldKind::Checkbox => {
            let checked = matches!(
                spec.default_value.to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on" | "да"
            );
            let state = if checked { "Yes" } else { "Off" };
            (
                "Btn",
                Object::Name(state.as_bytes().to_vec()),
                "/ZaDb 12 Tf 0 g",
            )
        }
        _ => (
            "Tx",
            Object::String(spec.default_value.as_bytes().to_vec(), StringFormat::Literal),
            "/Helv 12 Tf 0 g",
        ),
    };

    let field_id = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "FT" => ft,
        "T" => Object::String(spec.name.trim().as_bytes().to_vec(), StringFormat::Literal),
        "V" => val_obj,
        "Rect" => vec![x1.into(), y1.into(), x2.into(), y2.into()],
        "F" => 4, // Print flag
        "P" => page_id,
        "DA" => Object::String(da.as_bytes().to_vec(), StringFormat::Literal),
        "MK" => dictionary! {
            "BC" => vec![0.2.into(), 0.35.into(), 0.75.into()],
            "BG" => vec![0.96.into(), 0.98.into(), 1.0.into()],
        },
    });

    // Добавляем аннотацию в /Annots страницы
    let mut annots = match doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Annots").ok())
        .cloned()
    {
        Some(Object::Array(a)) => a,
        Some(Object::Reference(rid)) => doc
            .get_object(rid)
            .ok()
            .and_then(|o| o.as_array().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    annots.push(Object::Reference(field_id));
    if let Ok(Object::Dictionary(ref mut page_dict)) = doc.get_object_mut(page_id) {
        page_dict.set("Annots", Object::Array(annots));
    }

    // Регистрируем поле в /Catalog -> /AcroForm -> /Fields
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| DocForgeError::PdfEngine(e.to_string()))?;

    let helv_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });

    let existing_acro = doc
        .get_dictionary(catalog_id)
        .ok()
        .and_then(|d| d.get(b"AcroForm").ok())
        .cloned();

    match existing_acro {
        Some(Object::Reference(acro_id)) => {
            if let Ok(Object::Dictionary(ref mut acro)) = doc.get_object_mut(acro_id) {
                let mut fields = acro
                    .get(b"Fields")
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .cloned()
                    .unwrap_or_default();
                fields.push(Object::Reference(field_id));
                acro.set("Fields", Object::Array(fields));
                acro.set("NeedAppearances", true);
            }
        }
        Some(Object::Dictionary(mut acro)) => {
            let mut fields = acro
                .get(b"Fields")
                .ok()
                .and_then(|o| o.as_array().ok())
                .cloned()
                .unwrap_or_default();
            fields.push(Object::Reference(field_id));
            acro.set("Fields", Object::Array(fields));
            acro.set("NeedAppearances", true);
            if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
                cat.set("AcroForm", Object::Dictionary(acro));
            }
        }
        _ => {
            let acro_id = doc.add_object(dictionary! {
                "Fields" => vec![Object::Reference(field_id)],
                "NeedAppearances" => true,
                "DR" => dictionary! {
                    "Font" => dictionary! {
                        "Helv" => helv_id,
                    },
                },
            });
            if let Ok(Object::Dictionary(ref mut cat)) = doc.get_object_mut(catalog_id) {
                cat.set("AcroForm", acro_id);
            }
        }
    }

    doc.save(output)
        .map_err(|e| DocForgeError::PdfEngine(format!("Не удалось сохранить PDF с формой: {e}")))?;
    Ok(())
}

fn collect_acroform_field_ids(doc: &Document) -> Vec<ObjectId> {
    let Ok(catalog_id) = doc.trailer.get(b"Root").and_then(Object::as_reference) else {
        return Vec::new();
    };
    let Ok(catalog) = doc.get_dictionary(catalog_id) else {
        return Vec::new();
    };
    let acro = match catalog.get(b"AcroForm") {
        Ok(Object::Reference(id)) => doc.get_dictionary(*id).ok(),
        Ok(Object::Dictionary(d)) => Some(d),
        _ => None,
    };
    let Some(acro_dict) = acro else {
        return Vec::new();
    };
    let fields_arr = match acro_dict.get(b"Fields") {
        Ok(Object::Array(a)) => a.clone(),
        Ok(Object::Reference(id)) => doc
            .get_object(*id)
            .ok()
            .and_then(|o| o.as_array().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    let mut out = Vec::new();
    for item in fields_arr {
        if let Ok(id) = item.as_reference() {
            out.push(id);
        }
    }
    out
}

fn ensure_need_appearances(doc: &mut Document) {
    let Ok(catalog_id) = doc.trailer.get(b"Root").and_then(Object::as_reference) else {
        return;
    };
    let acro_ref = doc
        .get_dictionary(catalog_id)
        .ok()
        .and_then(|d| d.get(b"AcroForm").ok())
        .and_then(|o| o.as_reference().ok());

    if let Some(acro_id) = acro_ref {
        if let Ok(Object::Dictionary(ref mut acro)) = doc.get_object_mut(acro_id) {
            acro.set("NeedAppearances", true);
        }
    }
}

fn read_pdf_string(obj: Option<&Object>) -> Option<String> {
    match obj? {
        Object::String(bytes, _) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PdfEngine;

    #[test]
    fn creates_lists_and_fills_acroform_fields() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.pdf");
        let with_form = dir.path().join("with_form.pdf");
        let filled = dir.path().join("filled.pdf");

        PdfEngine::generate_benchmark_pdf(&base, 1).unwrap();

        add_form_field(
            &base,
            &with_form,
            &NewFormFieldSpec {
                page_1based: 1,
                name: "client_name".into(),
                kind: FormFieldKind::Text,
                default_value: "Ivan".into(),
                x_ratio: 0.1,
                y_ratio: 0.7,
                width_ratio: 0.4,
                height_ratio: 0.05,
            },
        )
        .unwrap();

        let fields = list_form_fields(&with_form).unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].name, "client_name");
        assert_eq!(fields[0].value, "Ivan");

        let mut map = HashMap::new();
        map.insert("client_name".to_string(), "DocForge User".to_string());
        let updated = fill_form_fields(&with_form, &filled, &map).unwrap();
        assert_eq!(updated, 1);

        let after = list_form_fields(&filled).unwrap();
        assert_eq!(after[0].value, "DocForge User");
    }
}
