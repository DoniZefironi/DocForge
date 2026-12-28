use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub fn edges() -> Vec<ConversionEdge> {
    vec![
        ConversionEdge {
            from: FormatId::Docx,
            to: FormatId::Txt,
            converter: ConverterId::NativeDocxToText,
            cost: 12,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Docx,
            to: FormatId::Md,
            converter: ConverterId::NativeDocxToMd,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Docx,
            to: FormatId::Html,
            converter: ConverterId::NativeDocxToHtml,
            cost: 16,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Txt,
            to: FormatId::Docx,
            converter: ConverterId::NativeTextToDocx,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Md,
            to: FormatId::Docx,
            converter: ConverterId::NativeTextToDocx,
            cost: 18,
            requires_tool: None,
        },
    ]
}

/// Извлекает абзацы текста из `word/document.xml` внутри файла `.docx` (чистый MIT-код, UTF-8 / кириллица).
pub fn extract_docx_paragraphs(input: &Path) -> Result<Vec<String>> {
    let file = std::fs::File::open(input)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| DocForgeError::InvalidArgument(format!("Некорректный DOCX-архив: {e}")))?;

    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|e| DocForgeError::InvalidArgument(format!("В DOCX нет word/document.xml: {e}")))?
        .read_to_string(&mut xml)?;

    let mut paragraphs = Vec::new();
    for raw_p in xml.split("<w:p").skip(1) {
        let end_idx = raw_p.find("</w:p>").unwrap_or(raw_p.len());
        let p_slice = &raw_p[..end_idx];

        let mut line = String::new();
        let mut rest = p_slice;
        while let Some(t_pos) = rest.find("<w:t") {
            rest = &rest[t_pos + 4..];
            if let Some(gt) = rest.find('>') {
                rest = &rest[gt + 1..];
                if let Some(close) = rest.find("</w:t>") {
                    line.push_str(&unescape_xml(&rest[..close]));
                    rest = &rest[close + 6..];
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if !line.trim().is_empty() {
            paragraphs.push(line);
        }
    }

    Ok(paragraphs)
}

/// Создаёт валидный файл Microsoft Word `.docx` из списка абзацев (поддержка UTF-8 и кириллицы).
pub fn write_paragraphs_to_docx(paragraphs: &[String], output: &Path) -> Result<()> {
    let file = std::fs::File::create(output)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("[Content_Types].xml", opts)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
    )?;

    zip.start_file("_rels/.rels", opts)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
    )?;

    let mut body_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
"#,
    );

    for p in paragraphs {
        if p == "\x0C" {
            body_xml.push_str("    <w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>\n");
            continue;
        }
        let escaped = escape_xml(p);
        body_xml.push_str(&format!(
            "    <w:p><w:r><w:t xml:space=\"preserve\">{escaped}</w:t></w:r></w:p>\n"
        ));
    }

    body_xml.push_str("    <w:sectPr/>\n  </w:body>\n</w:document>\n");

    zip.start_file("word/document.xml", opts)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(body_xml.as_bytes())?;
    zip.finish()
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    Ok(())
}

pub fn convert_docx_to_txt(input: &Path, output: &Path) -> Result<()> {
    let paragraphs = extract_docx_paragraphs(input)?;
    std::fs::write(output, paragraphs.join("\n\n"))?;
    Ok(())
}

pub fn convert_docx_to_md(input: &Path, output: &Path) -> Result<()> {
    let paragraphs = extract_docx_paragraphs(input)?;
    std::fs::write(output, paragraphs.join("\n\n"))?;
    Ok(())
}

pub fn convert_docx_to_html(input: &Path, output: &Path) -> Result<()> {
    let paragraphs = extract_docx_paragraphs(input)?;
    let body: String = paragraphs
        .into_iter()
        .map(|p| format!("<p>{}</p>", escape_xml(&p)))
        .collect::<Vec<_>>()
        .join("\n");
    let html = format!(
        "<!doctype html>\n<html lang=\"ru\">\n<head><meta charset=\"utf-8\"><style>body{{font-family:Segoe UI,Arial,sans-serif;max-width:860px;margin:2rem auto;line-height:1.6;}}</style></head>\n<body>\n{body}\n</body>\n</html>\n"
    );
    std::fs::write(output, html)?;
    Ok(())
}

pub fn convert_text_to_docx(input: &Path, output: &Path) -> Result<()> {
    let content = std::fs::read_to_string(input)?;
    let paragraphs: Vec<String> = content.lines().map(|l| l.to_string()).collect();
    write_paragraphs_to_docx(&paragraphs, output)
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_cyrillic_text_through_docx() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("ru.txt");
        let docx = dir.path().join("ru.docx");
        let txt_out = dir.path().join("ru_out.txt");

        std::fs::write(&src, "Заголовок документа\nПривет, DocForge!").unwrap();
        convert_text_to_docx(&src, &docx).unwrap();
        convert_docx_to_txt(&docx, &txt_out).unwrap();

        let extracted = std::fs::read_to_string(&txt_out).unwrap();
        assert!(extracted.contains("Заголовок документа"));
        assert!(extracted.contains("Привет, DocForge!"));
    }
}
