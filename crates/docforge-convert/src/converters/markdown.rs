use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{FormatId, Result};
use pulldown_cmark::{html, Options, Parser};
use std::path::Path;

pub fn edges() -> Vec<ConversionEdge> {
    vec![
        ConversionEdge {
            from: FormatId::Md,
            to: FormatId::Html,
            converter: ConverterId::NativeMarkdownToHtml,
            cost: 10,
            requires_tool: None,
        },
        ConversionEdge {
            from: FormatId::Txt,
            to: FormatId::Html,
            converter: ConverterId::NativeTextToHtml,
            cost: 15,
            requires_tool: None,
        },
    ]
}

pub fn convert_md_to_html(input: &Path, output: &Path) -> Result<()> {
    let md = std::fs::read_to_string(input)?;
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(&md, options);
    let mut body = String::new();
    html::push_html(&mut body, parser);

    let full_html = wrap_html_document(&body);
    std::fs::write(output, full_html)?;
    Ok(())
}

pub fn convert_txt_to_html(input: &Path, output: &Path) -> Result<()> {
    let txt = std::fs::read_to_string(input)?;
    let escaped = txt
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!("<pre>{escaped}</pre>");
    std::fs::write(output, wrap_html_document(&body))?;
    Ok(())
}

fn wrap_html_document(body: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"ru\">\n<head>\n<meta charset=\"utf-8\">\n<style>body{{font-family:Segoe UI,Arial,sans-serif;max-width:860px;margin:2rem auto;line-height:1.6;padding:0 1rem;}}pre{{white-space:pre-wrap;}}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n"
    )
}
