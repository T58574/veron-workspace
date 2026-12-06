//! Opening a folder in the file manager of the operating system.

use std::path::Path;

/// Opens a folder in the file manager of the operating system.
///
/// The folder is created if it does not exist yet, so the caller does not
/// have to care whether anything was ever written into it.
pub fn reveal_folder(path: &Path) -> Result<(), String> {
    let _ = std::fs::create_dir_all(path);

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch explorer: {}", e))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch open: {}", e))?;
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch xdg-open: {}", e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reveal_folder_creates_the_directory() {
        let dir = std::env::temp_dir().join(format!(
            "veron_test_folder_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        // The call itself may fail on a headless machine, but the directory
        // has to exist either way.
        let _ = reveal_folder(&dir);
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
