use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

pub fn edges() -> Vec<ConversionEdge> {
    vec![
        ConversionEdge {
            from: FormatId::Csv,
            to: FormatId::Html,
            converter: ConverterId::NativeSpreadsheet,
            cost: 12,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Csv,
            to: FormatId::Md,
            converter: ConverterId::NativeSpreadsheet,
            cost: 12,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Csv,
            to: FormatId::Txt,
            converter: ConverterId::NativeSpreadsheet,
            cost: 12,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Xlsx,
            to: FormatId::Csv,
            converter: ConverterId::NativeSpreadsheet,
            cost: 14,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Xlsx,
            to: FormatId::Html,
            converter: ConverterId::NativeSpreadsheet,
            cost: 15,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Xlsx,
            to: FormatId::Md,
            converter: ConverterId::NativeSpreadsheet,
            cost: 15,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Xlsx,
            to: FormatId::Txt,
            converter: ConverterId::NativeSpreadsheet,
            cost: 15,
            requires_tool: None,
        },
    ]
}

pub fn convert(input: &Path, output: &Path, from: FormatId, to: FormatId) -> Result<()> {
    let rows = match from {
        FormatId::Csv => parse_csv(&std::fs::read_to_string(input)?),
        FormatId::Xlsx => parse_xlsx_first_sheet(input)?,
        other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
    };

    match to {
        FormatId::Csv => {
            let csv = rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| {
                            if cell.contains(',') || cell.contains('"') || cell.contains('\n') {
                                format!("\"{}\"", cell.replace('"', "\"\""))
                            } else {
                                cell.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect::<Vec<_>>()
                .join("\n");
            std::fs::write(output, csv)?;
        }
        FormatId::Txt => {
            let txt = rows
                .iter()
                .map(|r| r.join("\t"))
                .collect::<Vec<_>>()
                .join("\n");
            std::fs::write(output, txt)?;
        }
        FormatId::Md => {
            std::fs::write(output, render_markdown_table(&rows))?;
        }
        FormatId::Html => {
            std::fs::write(output, render_html_table(&rows))?;
        }
        other => return Err(DocForgeError::UnsupportedFormat(other.to_string())),
    }

    Ok(())
}

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    // Поддерживаем как запятую, так и точку с запятой (часто встречается в русской локали Excel)
    let first_line = text.lines().next().unwrap_or("");
    let delimiter = if first_line.matches(';').count() > first_line.matches(',').count() {
        ';'
    } else {
        ','
    };

    let mut rows = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut cells = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;
        let mut chars = line.chars().peekable();

        while let Some(c) = chars.next() {
            if c == '"' {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
            } else if c == delimiter && !in_quotes {
                cells.push(current.trim().to_string());
                current.clear();
            } else {
                current.push(c);
            }
        }
        cells.push(current.trim().to_string());
        rows.push(cells);
    }
    rows
}

/// Читает первый лист `.xlsx` (sharedStrings + sheet1.xml) без внешних зависимостей.
fn parse_xlsx_first_sheet(input: &Path) -> Result<Vec<Vec<String>>> {
    let file = std::fs::File::open(input)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| DocForgeError::InvalidArgument(format!("Некорректный XLSX-архив: {e}")))?;

    let mut shared_strings = Vec::new();
    if let Ok(mut ss_file) = archive.by_name("xl/sharedStrings.xml") {
        let mut xml = String::new();
        ss_file.read_to_string(&mut xml)?;
        for si in xml.split("<si").skip(1) {
            let end = si.find("</si>").unwrap_or(si.len());
            shared_strings.push(extract_tag_text(&si[..end], "t"));
        }
    }

    let sheet_name = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
        .find(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
        .ok_or_else(|| DocForgeError::InvalidArgument("В XLSX не найдено листов".into()))?;

    let mut sheet_xml = String::new();
    archive
        .by_name(&sheet_name)
        .map_err(|e| DocForgeError::InvalidArgument(e.to_string()))?
        .read_to_string(&mut sheet_xml)?;

    let mut rows = Vec::new();
    for raw_row in sheet_xml.split("<row ").skip(1) {
        let end = raw_row.find("</row>").unwrap_or(raw_row.len());
        let row_slice = &raw_row[..end];
        let mut cells = Vec::new();

        for raw_cell in row_slice.split("<c ").skip(1) {
            let c_end = raw_cell.find("</c>").unwrap_or(raw_cell.len());
            let cell = &raw_cell[..c_end];
            let is_shared = cell.contains("t=\"s\"");
            let is_inline = cell.contains("t=\"inlineStr\"");

            let value = if is_inline {
                extract_tag_text(cell, "t")
            } else {
                let raw_v = extract_tag_text(cell, "v");
                if is_shared {
                    raw_v
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|idx| shared_strings.get(idx).cloned())
                        .unwrap_or(raw_v)
                } else {
                    raw_v
                }
            };
            cells.push(value);
        }

        if !cells.is_empty() {
            rows.push(cells);
        }
    }

    Ok(rows)
}

fn extract_tag_text(xml: &str, tag: &str) -> String {
    let open_prefix = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let mut out = String::new();
    let mut rest = xml;
    while let Some(pos) = rest.find(&open_prefix) {
        rest = &rest[pos + open_prefix.len()..];
        if let Some(gt) = rest.find('>') {
            rest = &rest[gt + 1..];
            if let Some(end) = rest.find(&close_tag) {
                out.push_str(&unescape_xml(&rest[..end]));
                rest = &rest[end + close_tag.len()..];
            } else {
                break;
            }
        } else {
            break;
        }
    }
    out
}

fn render_markdown_table(rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let fmt_row = |row: &[String]| -> String {
        let mut padded = Vec::with_capacity(cols);
        for i in 0..cols {
            padded.push(row.get(i).cloned().unwrap_or_default().replace('|', "\\|"));
        }
        format!("| {} |", padded.join(" | "))
    };

    let mut lines = Vec::with_capacity(rows.len() + 1);
    lines.push(fmt_row(&rows[0]));
    lines.push(format!("| {} |", vec!["---"; cols].join(" | ")));
    for row in &rows[1..] {
        lines.push(fmt_row(row));
    }
    lines.join("\n")
}

fn render_html_table(rows: &[Vec<String>]) -> String {
    let mut body = String::from("<table>\n");
    for (idx, row) in rows.iter().enumerate() {
        let tag = if idx == 0 { "th" } else { "td" };
        body.push_str("  <tr>");
        for cell in row {
            body.push_str(&format!("<{tag}>{}</{tag}>", escape_xml(cell)));
        }
        body.push_str("</tr>\n");
    }
    body.push_str("</table>");
    format!(
        "<!doctype html>\n<html lang=\"ru\">\n<head><meta charset=\"utf-8\"><style>body{{font-family:Segoe UI,Arial,sans-serif;margin:2rem;}}table{{border-collapse:collapse;width:100%;}}th,td{{border:1px solid #cbd5e1;padding:6px 10px;text-align:left;}}th{{background:#f1f5f9;}}</style></head>\n<body>\n{body}\n</body>\n</html>\n"
    )
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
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
    fn converts_semicolon_csv_to_markdown_and_html() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("prices.csv");
        let md = dir.path().join("prices.md");
        let html = dir.path().join("prices.html");

        std::fs::write(&csv, "Товар;Цена\n\"Кабель, 2м\";450\nАдаптер;1200\n").unwrap();
        convert(&csv, &md, FormatId::Csv, FormatId::Md).unwrap();
        convert(&csv, &html, FormatId::Csv, FormatId::Html).unwrap();

        let md_text = std::fs::read_to_string(&md).unwrap();
        assert!(md_text.contains("| Товар | Цена |"));
        assert!(md_text.contains("| Кабель, 2м | 450 |"));

        let html_text = std::fs::read_to_string(&html).unwrap();
        assert!(html_text.contains("<th>Товар</th>"));
        assert!(html_text.contains("<td>1200</td>"));
    }
}
