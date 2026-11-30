//! Safe HTTPS-only external link launcher for Windows default browser.

pub fn checked_url(value: &str) -> Result<String, String> {
    if value.len() > 4096 || value.chars().any(|c| c.is_control() || c == '\\') {
        return Err("Invalid source link".into());
    }
    let url = reqwest::Url::parse(value).map_err(|_| "Invalid source link")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Source links must be HTTPS pages without credentials".into());
    }
    Ok(url.into())
}

pub fn open(value: &str) -> Result<(), String> {
    let url = checked_url(value)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let operation: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        let target: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if (result as isize) <= 32 {
            return Err(
                "Windows could not open this page. Check your default browser and try again."
                    .into(),
            );
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Opening the default browser is supported in the Windows app.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_official_https_pages() {
        for url in [
            "https://ko-fi.com/aithaezio",
            "https://github.com/AithaEzio?tab=repositories",
            "https://github.com/MatteoKartoon/BiRefNet",
            "https://huggingface.co/Acly/BiRefNet-toonout-GGUF",
        ] {
            assert_eq!(checked_url(url).unwrap(), url);
        }
    }

    #[test]
    fn rejects_non_https_paths_and_credentials() {
        for url in [
            "file:///C:/Windows/notepad.exe",
            "C:\\Windows\\notepad.exe",
            "javascript:alert(1)",
            "data:text/html,test",
            "http://example.com",
            "https://user:password@example.com",
            "https://user@example.com",
            "https://example.com/\0bad",
            "https://example.com\\bad",
            "",
        ] {
            assert!(checked_url(url).is_err(), "{url}");
        }
        assert!(checked_url(&format!("https://example.com/{}", "a".repeat(4096))).is_err());
    }
}
