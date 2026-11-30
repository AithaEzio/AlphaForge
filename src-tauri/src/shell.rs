//! Windows Explorer shell helpers (reveal file, open folder).

use std::path::Path;

pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if !path.exists() {
            return Err("File no longer exists on disk.".into());
        }
        let arg = format!("/select,{}", path.display());
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("Could not open Explorer: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Reveal in Explorer is supported on Windows.".into())
    }
}

pub fn open_folder(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if !path.exists() {
            return Err("Folder does not exist.".into());
        }
        std::process::Command::new("explorer.exe")
            .arg(path)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("Could not open folder: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Open folder is supported on Windows.".into())
    }
}
