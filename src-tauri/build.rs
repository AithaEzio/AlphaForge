fn main() {
    tauri_build::build();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let resource =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("resource.rc");
        if let Ok(source) = std::fs::read_to_string(&resource) {
            let description =
                "AlphaForge — Lossless local anime background removal and metadata stripping.";
            let revised = source
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("VALUE \"FileDescription\",") {
                        format!("VALUE \"FileDescription\", \"{}\"", description)
                    } else {
                        line.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let _ = std::fs::write(&resource, revised);
            if let Ok(status) = std::process::Command::new("rc.exe")
                .arg("/nologo")
                .arg("/fo")
                .arg(resource.with_extension("lib"))
                .arg(&resource)
                .status()
            {
                assert!(status.success(), "AlphaForge Windows resource compilation failed");
            }
        }
    }
}
