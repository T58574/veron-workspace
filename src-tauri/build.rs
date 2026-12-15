fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("icon.ico");
        res.set("ProductName", "Veron");
        res.set(
            "FileDescription",
            "Veron Terminal Multiplexer & AI Agent Workspace",
        );
        res.set("CompanyName", "Veron");
        res.set("OriginalFilename", "veron.exe");
        res.set("InternalName", "veron");
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            eprintln!("cargo:warning=Failed to compile windows resource: {}", e);
        }
    }
}
