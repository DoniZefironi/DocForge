use crate::converters::docx_native::write_paragraphs_to_docx;
use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub fn edges() -> Vec<ConversionEdge> {
    vec![
        // FB2 -> TXT / MD / HTML / DOCX
        ConversionEdge {
            from: FormatId::Fb2,
            to: FormatId::Txt,
            converter: ConverterId::NativeEbook,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Fb2,
            to: FormatId::Md,
            converter: ConverterId::NativeEbook,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Fb2,
            to: FormatId::Html,
            converter: ConverterId::NativeEbook,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Fb2,
            to: FormatId::Docx,
            converter: ConverterId::NativeEbook,
            cost: 16,
            requires_tool: None,
        },
        // EPUB -> TXT / MD / HTML / DOCX
        ConversionEdge {
            from: FormatId::Epub,
            to: FormatId::Txt,
            converter: ConverterId::NativeEbook,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Epub,
            to: FormatId::Md,
            converter: ConverterId::NativeEbook,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Epub,
            to: FormatId::Html,
            converter: ConverterId::NativeEbook,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Epub,
            to: FormatId::Docx,
            converter: ConverterId::NativeEbook,
            cost: 16,
            requires_tool: None,
        },
        // TXT / MD / HTML / FB2 -> EPUB
        ConversionEdge {
            from: FormatId::Txt,
            to: FormatId::Epub,
            converter: ConverterId::NativeEbook,
            cost: 16,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Md,
            to: FormatId::Epub,
            converter: ConverterId::NativeEbook,
            cost: 16,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Html,
            to: FormatId::Epub,
            converter: ConverterId::NativeEbook,
            cost: 16,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Fb2,
            to: FormatId::Epub,
            converter: ConverterId::NativeEbook,
            cost: 16,
            requires_tool: None,
        },
    ]
}

pub fn convert(input: &Path, output: &Path, from: FormatId, to: FormatId) -> Result<()> {
    let title = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("DocForge Book")
        .to_string();

    let paragraphs = match from {
        FormatId::Fb2 => extract_fb2_paragraphs(&std::fs::read_to_string(input)?),
        FormatId::Epub => extract_epub_paragraphs(input)?,
        FormatId::Txt | FormatId::Md => std::fs::read_to_string(input)?
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        FormatId::Html => extract_html_paragraphs(&std::fs::read_to_string(input)?),
        other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
    };

    match to {
        FormatId::Txt | FormatId::Md => {
            std::fs::write(output, paragraphs.join("\n\n"))?;
        }
        FormatId::Html => {
            let body = paragraphs
                .iter()
                .map(|p| format!("<p>{}</p>", escape_xml(p)))
                .collect::<Vec<_>>()
                .join("\n");
            let html = format!(
                "<!doctype html>\n<html lang=\"ru\">\n<head><meta charset=\"utf-8\"><title>{}</title><style>body{{font-family:Georgia,serif;max-width:740px;margin:2rem auto;line-height:1.7;padding:0 1rem;}}</style></head>\n<body>\n<h1>{}</h1>\n{body}\n</body>\n</html>\n",
                escape_xml(&title),
                escape_xml(&title)
            );
            std::fs::write(output, html)?;
        }
        FormatId::Docx => {
            write_paragraphs_to_docx(&paragraphs, output)?;
        }
        FormatId::Epub => {
            write_epub(&title, &paragraphs, output)?;
        }
        other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
    }

    Ok(())
}

fn extract_fb2_paragraphs(xml: &str) -> Vec<String> {
    let body = xml
        .find("<body")
        .map(|i| &xml[i..])
        .unwrap_or(xml);
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(p_start) = rest.find("<p") {
        rest = &rest[p_start + 2..];
        if let Some(gt) = rest.find('>') {
            rest = &rest[gt + 1..];
            if let Some(p_end) = rest.find("</p>") {
                let plain = strip_tags(&rest[..p_end]);
                let clean = unescape_xml(&plain).trim().to_string();
                if !clean.is_empty() {
                    out.push(clean);
                }
                rest = &rest[p_end + 4..];
            } else {
                break;
            }
        } else {
            break;
        }
    }
    out
}

fn extract_epub_paragraphs(input: &Path) -> Result<Vec<String>> {
    let file = std::fs::File::open(input)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| DocForgeError::InvalidArgument(format!("Некорректный EPUB-архив: {e}")))?;

    let mut names: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|n| {
            let low = n.to_ascii_lowercase();
            (low.ends_with(".xhtml") || low.ends_with(".html") || low.ends_with(".htm"))
                && !low.contains("nav")
        })
        .collect();
    names.sort();

    let mut out = Vec::new();
    for name in names {
        if let Ok(mut entry) = archive.by_name(&name) {
            let mut html = String::new();
            if entry.read_to_string(&mut html).is_ok() {
                out.extend(extract_html_paragraphs(&html));
            }
        }
    }
    Ok(out)
}

fn extract_html_paragraphs(html: &str) -> Vec<String> {
    let body = html
        .find("<body")
        .map(|i| &html[i..])
        .unwrap_or(html);
    let mut out = Vec::new();
    for chunk in body.split("</p>") {
        if let Some(start) = chunk.rfind("<p") {
            let slice = &chunk[start..];
            if let Some(gt) = slice.find('>') {
                let text = unescape_xml(&strip_tags(&slice[gt + 1..])).trim().to_string();
                if !text.is_empty() {
                    out.push(text);
                }
            }
        }
    }
    if out.is_empty() {
        let plain = unescape_xml(&strip_tags(body));
        for line in plain.lines() {
            let t = line.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
    }
    out
}

fn write_epub(title: &str, paragraphs: &[String], output: &Path) -> Result<()> {
    let file = std::fs::File::create(output)?;
    let mut zip = ZipWriter::new(file);

    // По стандарту EPUB файл `mimetype` обязан идти первым без сжатия
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(b"application/epub+zip")?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("META-INF/container.xml", deflated)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )?;

    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:docforge-epub</dc:identifier>
    <dc:title>{}</dc:title>
    <dc:language>ru</dc:language>
  </metadata>
  <manifest>
    <item id="ch1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"#,
        escape_xml(title)
    );
    zip.start_file("OEBPS/content.opf", deflated)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(opf.as_bytes())?;

    let body = paragraphs
        .iter()
        .map(|p| format!("    <p>{}</p>", escape_xml(p)))
        .collect::<Vec<_>>()
        .join("\n");
    let xhtml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="ru">
  <head><meta charset="utf-8"/><title>{}</title></head>
  <body>
    <h1>{}</h1>
{body}
  </body>
</html>"#,
        escape_xml(title),
        escape_xml(title)
    );
    zip.start_file("OEBPS/chapter1.xhtml", deflated)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    zip.write_all(xhtml.as_bytes())?;

    zip.finish()
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?;
    Ok(())
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
    fn converts_fb2_to_epub_and_back_to_txt() {
        let dir = tempfile::tempdir().unwrap();
        let fb2 = dir.path().join("book.fb2");
        let epub = dir.path().join("book.epub");
        let txt = dir.path().join("book.txt");

        std::fs::write(
            &fb2,
            r#"<?xml version="1.0" encoding="utf-8"?><FictionBook><body><section><p>Глава первая.</p><p>Привет из FB2!</p></section></body></FictionBook>"#,
        )
        .unwrap();

        convert(&fb2, &epub, FormatId::Fb2, FormatId::Epub).unwrap();
        convert(&epub, &txt, FormatId::Epub, FormatId::Txt).unwrap();

        let extracted = std::fs::read_to_string(&txt).unwrap();
        assert!(extracted.contains("Глава первая."));
        assert!(extracted.contains("Привет из FB2!"));
    }
}
