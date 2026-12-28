use crate::graph::{ConversionEdge, ConverterId};
use docforge_core::{DocForgeError, FormatId, Result};
use docforge_tools::{run_external_command, ExternalToolKind, ToolRegistry};
use std::path::Path;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const DOC_SOURCES: &[FormatId] = &[
    FormatId::Docx,
    FormatId::Doc,
    FormatId::Rtf,
    FormatId::Odt,
    FormatId::Html,
    FormatId::Txt,
    FormatId::Pdf,
];

const DOC_TARGETS: &[FormatId] = &[
    FormatId::Pdf,
    FormatId::Docx,
    FormatId::Odt,
    FormatId::Rtf,
    FormatId::Html,
    FormatId::Txt,
];

const SHEET_SOURCES: &[FormatId] = &[FormatId::Xlsx, FormatId::Xls, FormatId::Ods, FormatId::Csv];
const SHEET_TARGETS: &[FormatId] = &[FormatId::Pdf, FormatId::Xlsx, FormatId::Ods, FormatId::Csv, FormatId::Html];

const SLIDE_SOURCES: &[FormatId] = &[FormatId::Pptx, FormatId::Ppt, FormatId::Odp];
const SLIDE_TARGETS: &[FormatId] = &[FormatId::Pdf, FormatId::Pptx, FormatId::Odp];

pub fn edges() -> Vec<ConversionEdge> {
    let mut out = Vec::new();
    for &from in DOC_SOURCES {
        for &to in DOC_TARGETS {
            if from != to {
                let cost = if from == FormatId::Pdf { 40 } else { 15 };
                out.push(ConversionEdge {
                    from,
                    to,
                    converter: ConverterId::LibreOffice,
                    cost,
                    requires_tool: Some(ExternalToolKind::LibreOffice),
                });
            }
        }
    }
    for &from in SHEET_SOURCES {
        for &to in SHEET_TARGETS {
            if from != to {
                out.push(ConversionEdge {
                    from,
                    to,
                    converter: ConverterId::LibreOffice,
                    cost: 12,
                    requires_tool: Some(ExternalToolKind::LibreOffice),
                });
            }
        }
    }
    for &from in SLIDE_SOURCES {
        for &to in SLIDE_TARGETS {
            if from != to {
                out.push(ConversionEdge {
                    from,
                    to,
                    converter: ConverterId::LibreOffice,
                    cost: 12,
                    requires_tool: Some(ExternalToolKind::LibreOffice),
                });
            }
        }
    }
    out
}

pub async fn convert(
    input: &Path,
    output: &Path,
    target: FormatId,
    tools: &ToolRegistry,
    cancel: CancellationToken,
) -> Result<()> {
    let info = tools.detect(ExternalToolKind::LibreOffice);
    let soffice = info.path.ok_or_else(|| DocForgeError::ExternalToolMissing {
        tool: "LibreOffice".to_string(),
        hint: info.install_hint,
    })?;

    let profile_dir = tempfile::tempdir()?;
    let out_dir = tempfile::tempdir()?;

    let profile_uri = format!(
        "file:///{}",
        profile_dir.path().to_string_lossy().replace('\\', "/")
    );

    let args = vec![
        "--headless".to_string(),
        "--nologo".to_string(),
        "--nodefault".to_string(),
        "--nofirststartwizard".to_string(),
        format!("-env:UserInstallation={profile_uri}"),
        "--convert-to".to_string(),
        target.extension().to_string(),
        "--outdir".to_string(),
        out_dir.path().to_string_lossy().into_owned(),
        input.to_string_lossy().into_owned(),
    ];

    run_external_command("LibreOffice", &soffice, &args, Duration::from_secs(180), cancel).await?;

    let expected_stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| DocForgeError::InvalidArgument("Некорректное имя входного файла".into()))?;
    let produced = out_dir
        .path()
        .join(format!("{expected_stem}.{}", target.extension()));

    if !produced.exists() {
        return Err(DocForgeError::ExternalToolFailed {
            tool: "LibreOffice".to_string(),
            details: format!(
                "Выходной файл не был создан (ожидался {})",
                produced.display()
            ),
        });
    }

    std::fs::copy(&produced, output)?;
    Ok(())
}
