use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalToolKind {
    Pdfium,
    Qpdf,
    LibreOffice,
    Tesseract,
    Pandoc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolInfo {
    pub kind: ExternalToolKind,
    pub display_name: String,
    pub license: String,
    pub available: bool,
    pub path: Option<PathBuf>,
    pub install_hint: String,
}

#[derive(Debug, Clone, Default)]
pub struct ToolRegistry {
    custom_paths: HashMap<ExternalToolKind, PathBuf>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_custom_path(mut self, kind: ExternalToolKind, path: PathBuf) -> Self {
        self.custom_paths.insert(kind, path);
        self
    }

    pub fn tools_data_dir() -> Option<PathBuf> {
        dirs::data_local_dir().map(|d| d.join("DocForge").join("tools"))
    }

    pub fn detect(&self, kind: ExternalToolKind) -> ToolInfo {
        let path = self
            .custom_paths
            .get(&kind)
            .filter(|p| p.exists())
            .cloned()
            .or_else(|| self.find_default_path(kind));

        let (display_name, license, install_hint) = match kind {
            ExternalToolKind::Pdfium => (
                "PDFium (библиотека рендеринга PDF)",
                "Apache-2.0 / BSD-3-Clause",
                "Поместите pdfium.dll рядом с docforge.exe или в %LOCALAPPDATA%\\DocForge\\tools\\pdfium\\pdfium.dll",
            ),
            ExternalToolKind::Qpdf => (
                "qpdf (AES-256 шифрование и оптимизация PDF)",
                "Apache-2.0 (внешний процесс)",
                "Опционально: winget install QPDF.QPDF (без него используется встроенное 128-битное шифрование)",
            ),
            ExternalToolKind::LibreOffice => (
                "LibreOffice (конвертация DOC/DOCX/RTF/ODT)",
                "MPL-2.0 (внешний процесс)",
                "Установите LibreOffice (winget install TheDocumentFoundation.LibreOffice) или укажите путь к soffice.exe",
            ),
            ExternalToolKind::Tesseract => (
                "Tesseract OCR (распознавание сканов RU/EN)",
                "Apache-2.0 (внешний процесс)",
                "Установите Tesseract OCR (winget install UB-Mannheim.TesseractOCR) или укажите путь к tesseract.exe",
            ),
            ExternalToolKind::Pandoc => (
                "Pandoc (расширенная конвертация разметки)",
                "GPL-2.0+ (внешний процесс)",
                "Установите Pandoc (winget install JohnMacFarlane.Pandoc) или укажите путь к pandoc.exe",
            ),
        };

        ToolInfo {
            kind,
            display_name: display_name.to_string(),
            license: license.to_string(),
            available: path.is_some(),
            path,
            install_hint: install_hint.to_string(),
        }
    }

    pub fn detect_all(&self) -> Vec<ToolInfo> {
        [
            ExternalToolKind::Pdfium,
            ExternalToolKind::Qpdf,
            ExternalToolKind::LibreOffice,
            ExternalToolKind::Tesseract,
            ExternalToolKind::Pandoc,
        ]
        .into_iter()
        .map(|k| self.detect(k))
        .collect()
    }

    fn find_default_path(&self, kind: ExternalToolKind) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Some(tools_dir) = Self::tools_data_dir() {
            match kind {
                ExternalToolKind::Pdfium => {
                    candidates.push(tools_dir.join("pdfium").join("pdfium.dll"));
                    candidates.push(tools_dir.join("pdfium.dll"));
                }
                ExternalToolKind::Qpdf => {
                    candidates.push(tools_dir.join("qpdf").join("bin").join("qpdf.exe"));
                }
                ExternalToolKind::LibreOffice => {
                    candidates.push(tools_dir.join("libreoffice").join("program").join("soffice.exe"));
                }
                ExternalToolKind::Tesseract => {
                    candidates.push(tools_dir.join("tesseract").join("tesseract.exe"));
                }
                ExternalToolKind::Pandoc => {
                    candidates.push(tools_dir.join("pandoc").join("pandoc.exe"));
                }
            }
        }

        if kind == ExternalToolKind::Pdfium {
            if let Ok(exe) = env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join("pdfium.dll"));
                    candidates.push(dir.join("binaries").join("pdfium.dll"));
                }
            }
            if let Ok(cwd) = env::current_dir() {
                candidates.push(cwd.join("vendor").join("pdfium").join("bin").join("pdfium.dll"));
                candidates.push(cwd.join("vendor").join("pdfium").join("pdfium.dll"));
                candidates.push(cwd.join("src-tauri").join("binaries").join("pdfium.dll"));
            }
        }

        #[cfg(windows)]
        match kind {
            ExternalToolKind::LibreOffice => {
                candidates.push(PathBuf::from(r"C:\Program Files\LibreOffice\program\soffice.exe"));
                candidates.push(PathBuf::from(r"C:\Program Files (x86)\LibreOffice\program\soffice.exe"));
            }
            ExternalToolKind::Tesseract => {
                candidates.push(PathBuf::from(r"C:\Program Files\Tesseract-OCR\tesseract.exe"));
            }
            ExternalToolKind::Pandoc => {
                candidates.push(PathBuf::from(r"C:\Program Files\Pandoc\pandoc.exe"));
            }
            ExternalToolKind::Qpdf => {
                candidates.push(PathBuf::from(r"C:\Program Files\qpdf\bin\qpdf.exe"));
            }
            ExternalToolKind::Pdfium => {}
        }

        for candidate in candidates {
            if candidate.exists() {
                return Some(candidate);
            }
        }

        let bin_name = match kind {
            ExternalToolKind::Pdfium => return None,
            ExternalToolKind::Qpdf => if cfg!(windows) { "qpdf.exe" } else { "qpdf" },
            ExternalToolKind::LibreOffice => if cfg!(windows) { "soffice.exe" } else { "soffice" },
            ExternalToolKind::Tesseract => if cfg!(windows) { "tesseract.exe" } else { "tesseract" },
            ExternalToolKind::Pandoc => if cfg!(windows) { "pandoc.exe" } else { "pandoc" },
        };

        find_in_path(bin_name)
    }
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let full = Path::new(&dir).join(binary);
        if full.exists() {
            return Some(full);
        }
    }
    None
}
