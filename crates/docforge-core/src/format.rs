use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatCategory {
    Document,
    Text,
    Spreadsheet,
    Presentation,
    Ebook,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatId {
    Pdf,
    Docx,
    Doc,
    Rtf,
    Odt,
    Txt,
    Md,
    Html,
    Xlsx,
    Xls,
    Ods,
    Csv,
    Pptx,
    Ppt,
    Odp,
    Epub,
    Fb2,
    Png,
    Jpg,
    Webp,
    Tiff,
    Bmp,
    Svg,
    Ico,
}

impl FormatId {
    pub const ALL: &'static [FormatId] = &[
        FormatId::Pdf,
        FormatId::Docx,
        FormatId::Doc,
        FormatId::Rtf,
        FormatId::Odt,
        FormatId::Txt,
        FormatId::Md,
        FormatId::Html,
        FormatId::Xlsx,
        FormatId::Xls,
        FormatId::Ods,
        FormatId::Csv,
        FormatId::Pptx,
        FormatId::Ppt,
        FormatId::Odp,
        FormatId::Epub,
        FormatId::Fb2,
        FormatId::Png,
        FormatId::Jpg,
        FormatId::Webp,
        FormatId::Tiff,
        FormatId::Bmp,
        FormatId::Svg,
        FormatId::Ico,
    ];

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "docx" => Some(Self::Docx),
            "doc" => Some(Self::Doc),
            "rtf" => Some(Self::Rtf),
            "odt" => Some(Self::Odt),
            "txt" => Some(Self::Txt),
            "md" | "markdown" => Some(Self::Md),
            "html" | "htm" => Some(Self::Html),
            "xlsx" => Some(Self::Xlsx),
            "xls" => Some(Self::Xls),
            "ods" => Some(Self::Ods),
            "csv" => Some(Self::Csv),
            "pptx" => Some(Self::Pptx),
            "ppt" => Some(Self::Ppt),
            "odp" => Some(Self::Odp),
            "epub" => Some(Self::Epub),
            "fb2" => Some(Self::Fb2),
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpg),
            "webp" => Some(Self::Webp),
            "tif" | "tiff" => Some(Self::Tiff),
            "bmp" => Some(Self::Bmp),
            "svg" => Some(Self::Svg),
            "ico" => Some(Self::Ico),
            _ => None,
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|s| s.to_str())
            .and_then(Self::from_extension)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Doc => "doc",
            Self::Rtf => "rtf",
            Self::Odt => "odt",
            Self::Txt => "txt",
            Self::Md => "md",
            Self::Html => "html",
            Self::Xlsx => "xlsx",
            Self::Xls => "xls",
            Self::Ods => "ods",
            Self::Csv => "csv",
            Self::Pptx => "pptx",
            Self::Ppt => "ppt",
            Self::Odp => "odp",
            Self::Epub => "epub",
            Self::Fb2 => "fb2",
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Tiff => "tiff",
            Self::Bmp => "bmp",
            Self::Svg => "svg",
            Self::Ico => "ico",
        }
    }

    pub fn category(self) -> FormatCategory {
        match self {
            Self::Pdf | Self::Docx | Self::Doc | Self::Rtf | Self::Odt => FormatCategory::Document,
            Self::Txt | Self::Md | Self::Html => FormatCategory::Text,
            Self::Xlsx | Self::Xls | Self::Ods | Self::Csv => FormatCategory::Spreadsheet,
            Self::Pptx | Self::Ppt | Self::Odp => FormatCategory::Presentation,
            Self::Epub | Self::Fb2 => FormatCategory::Ebook,
            Self::Png | Self::Jpg | Self::Webp | Self::Tiff | Self::Bmp | Self::Svg | Self::Ico => {
                FormatCategory::Image
            }
        }
    }
}

impl fmt::Display for FormatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.extension().to_ascii_uppercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_common_extensions() {
        assert_eq!(FormatId::from_extension("PDF"), Some(FormatId::Pdf));
        assert_eq!(FormatId::from_extension(".jpeg"), Some(FormatId::Jpg));
        assert_eq!(FormatId::from_extension("markdown"), Some(FormatId::Md));
        assert_eq!(FormatId::from_extension("xlsx"), Some(FormatId::Xlsx));
        assert_eq!(FormatId::from_extension("pptx"), Some(FormatId::Pptx));
        assert_eq!(FormatId::from_extension("fb2"), Some(FormatId::Fb2));
        assert_eq!(FormatId::from_extension("epub"), Some(FormatId::Epub));
        assert_eq!(FormatId::from_extension("unknown"), None);
    }
}
