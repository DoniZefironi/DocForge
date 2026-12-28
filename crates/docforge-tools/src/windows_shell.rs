use docforge_core::{DocForgeError, Result};
use std::path::Path;

/// Проверяет, зарегистрированы ли пункты DocForge в контекстном меню Проводника Windows (HKCU).
pub fn is_context_menu_registered() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(r"Software\Classes\*\shell\DocForgeConvert")
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Регистрирует пункты «Открыть в DocForge» (для PDF) и «Конвертировать через DocForge» в HKCU (без прав администратора).
pub fn register_context_menu(exe_path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let exe = exe_path.display().to_string();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);

        // 1. Для PDF: «Открыть в DocForge»
        let (pdf_key, _) = hkcu
            .create_subkey(r"Software\Classes\SystemFileAssociations\.pdf\shell\DocForgeOpen")
            .map_err(DocForgeError::Io)?;
        pdf_key
            .set_value("", &"Открыть в DocForge")
            .map_err(DocForgeError::Io)?;
        pdf_key.set_value("Icon", &exe).map_err(DocForgeError::Io)?;

        let (pdf_cmd, _) = pdf_key
            .create_subkey("command")
            .map_err(DocForgeError::Io)?;
        pdf_cmd
            .set_value("", &format!("\"{exe}\" \"%1\""))
            .map_err(DocForgeError::Io)?;

        // 2. Для любых файлов: «Конвертировать через DocForge»
        let (all_key, _) = hkcu
            .create_subkey(r"Software\Classes\*\shell\DocForgeConvert")
            .map_err(DocForgeError::Io)?;
        all_key
            .set_value("", &"Конвертировать через DocForge")
            .map_err(DocForgeError::Io)?;
        all_key.set_value("Icon", &exe).map_err(DocForgeError::Io)?;

        let (all_cmd, _) = all_key
            .create_subkey("command")
            .map_err(DocForgeError::Io)?;
        all_cmd
            .set_value("", &format!("\"{exe}\" --convert \"%1\""))
            .map_err(DocForgeError::Io)?;

        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = exe_path;
        Err(DocForgeError::InvalidArgument(
            "Интеграция в контекстное меню поддерживается только на Windows".into(),
        ))
    }
}

/// Удаляет пункты DocForge из контекстного меню Проводника Windows (HKCU).
pub fn unregister_context_menu() -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu
            .delete_subkey_all(r"Software\Classes\SystemFileAssociations\.pdf\shell\DocForgeOpen");
        let _ = hkcu.delete_subkey_all(r"Software\Classes\*\shell\DocForgeConvert");
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}
