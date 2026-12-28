use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionOptions {
    /// Ширина рендера страницы в пикселях для PDF → изображения / OCR (например, 1600 ≈ 200 DPI A4).
    pub render_width: u32,
    /// Качество сжатия JPEG (1..=100).
    pub jpeg_quality: u8,
    /// Языки для Tesseract OCR (например, "rus+eng", "rus", "eng").
    pub ocr_lang: String,
    /// Использовать OCR при конвертации PDF/изображений в текст или searchable PDF.
    pub enable_ocr: bool,
}

impl Default for ConversionOptions {
    fn default() -> Self {
        Self {
            render_width: 1600,
            jpeg_quality: 85,
            ocr_lang: "rus+eng".to_string(),
            enable_ocr: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub options: ConversionOptions,
}

impl ConversionPreset {
    pub fn builtins() -> Vec<Self> {
        vec![
            Self {
                id: "balanced".to_string(),
                name: "Сбалансированный".to_string(),
                description: "Оптимальный баланс качества и размера (1600px, JPEG 85%).".to_string(),
                options: ConversionOptions::default(),
            },
            Self {
                id: "print".to_string(),
                name: "Для печати (высокое качество)".to_string(),
                description: "Высокое разрешение ~300 DPI для печати и архивов (2480px, JPEG 95%).".to_string(),
                options: ConversionOptions {
                    render_width: 2480,
                    jpeg_quality: 95,
                    ocr_lang: "rus+eng".to_string(),
                    enable_ocr: false,
                },
            },
            Self {
                id: "mail".to_string(),
                name: "Для почты (минимальный размер)".to_string(),
                description: "Компактные файлы для быстрой пересылки (1100px, JPEG 70%).".to_string(),
                options: ConversionOptions {
                    render_width: 1100,
                    jpeg_quality: 70,
                    ocr_lang: "rus+eng".to_string(),
                    enable_ocr: false,
                },
            },
            Self {
                id: "ocr_scan".to_string(),
                name: "Распознавание сканов (OCR RU+EN)".to_string(),
                description: "Повышенная чёткость (2200px) и локальный OCR (русский + английский).".to_string(),
                options: ConversionOptions {
                    render_width: 2200,
                    jpeg_quality: 90,
                    ocr_lang: "rus+eng".to_string(),
                    enable_ocr: true,
                },
            },
        ]
    }
}
