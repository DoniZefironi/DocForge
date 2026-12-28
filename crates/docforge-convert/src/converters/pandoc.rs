use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use docforge_tools::{run_external_command, ExternalToolKind, ToolRegistry};
use std::path::Path;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const SOURCES: &[FormatId] = &[
    FormatId::Md,
    FormatId::Html,
    FormatId::Docx,
    FormatId::Odt,
    FormatId::Rtf,
    FormatId::Epub,
    FormatId::Fb2,
    FormatId::Csv,
];

const TARGETS: &[FormatId] = &[
    FormatId::Docx,
    FormatId::Epub,
    FormatId::Html,
    FormatId::Md,
    FormatId::Odt,
    FormatId::Rtf,
    FormatId::Txt,
];

pub fn edges() -> Vec<ConversionEdge> {
    let mut out = Vec::new();
    for &from in SOURCES {
        for &to in TARGETS {
            if from != to {
                // Pandoc даёт отличное качество разметки для MD/HTML/EPUB/FB2/DOCX
                out.push(ConversionEdge {
                    from,
                    to,
                    converter: ConverterId::Pandoc,
                    cost: 11,
                    requires_tool: Some(ExternalToolKind::Pandoc),
                });
            }
        }
    }
    out
}

pub async fn convert(
    input: &Path,
    output: &Path,
    from: FormatId,
    to: FormatId,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<()> {
    let info = tools.detect(ExternalToolKind::Pandoc);
    let pandoc = info.path.ok_or_else(|| DocForgeError::ExternalToolMissing {
        tool: "Pandoc".to_string(),
        hint: info.install_hint,
    })?;

    let mut args = vec![
        "-f".to_string(),
        pandoc_format(from).to_string(),
        "-t".to_string(),
        pandoc_format(to).to_string(),
        "-o".to_string(),
        output.to_string_lossy().into_owned(),
    ];
    if to == FormatId::Html {
        args.push("--standalone".to_string());
    }
    args.push(input.to_string_lossy().into_owned());

    run_external_command("Pandoc", &pandoc, &args, Duration::from_secs(120), cancel).await?;
    Ok(())
}

fn pandoc_format(fmt: FormatId) -> &'static str {
    match fmt {
        FormatId::Md => "markdown",
        FormatId::Html => "html",
        FormatId::Docx => "docx",
        FormatId::Odt => "odt",
        FormatId::Rtf => "rtf",
        FormatId::Epub => "epub",
        FormatId::Fb2 => "fb2",
        FormatId::Csv => "csv",
        FormatId::Txt => "plain",
        _ => "plain",
    }
}
