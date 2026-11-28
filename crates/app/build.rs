//! On Windows: puts LumiFi's icon and version into the .exe (Explorer, taskbar, installer).

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/lumifi.ico");
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../../packaging/windows/lumifi.ico")
                .set("ProductName", "LumiFi")
                .set("FileDescription", "LumiFi")
                .set("CompanyName", "hydese")
                .set("LegalCopyright", "GPL v3");
            if let Err(error) = res.compile() {
                println!("cargo:warning=icona non incorporata: {error}");
            }
        }
    }
}
