use thiserror::Error;

pub type Result<T> = std::result::Result<T, DocForgeError>;

#[derive(Debug, Error)]
pub enum DocForgeError {
    #[error("Ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),

    #[error("Неподдерживаемый формат файла: {0}")]
    UnsupportedFormat(String),

    #[error("Не найден маршрут конвертации из {from} в {to}. {hint}")]
    NoConversionPath {
        from: String,
        to: String,
        hint: String,
    },

    #[error("Не найден внешний движок «{tool}». {hint}")]
    ExternalToolMissing { tool: String, hint: String },

    #[error("Ошибка внешнего движка «{tool}»: {details}")]
    ExternalToolFailed { tool: String, details: String },

    #[error("Ошибка PDF-движка: {0}")]
    PdfEngine(String),

    #[error("Задача отменена пользователем")]
    Cancelled,

    #[error("Таймаут выполнения операции ({seconds} с)")]
    Timeout { seconds: u64 },

    #[error("Некорректные параметры: {0}")]
    InvalidArgument(String),
}
