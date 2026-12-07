fn main() {
    println!("cargo:rerun-if-changed=assets/phrasebar.ico");
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            if std::path::Path::new("assets/phrasebar.ico").exists() {
                res.set_icon("assets/phrasebar.ico");
            }
            res.set("ProductName", "Phrasebar");
            res.set(
                "FileDescription",
                "Phrasebar — Instant Local Open-Model Sentence Rephraser (;;)",
            );
            res.set("CompanyName", "Amritpal Singh");
            let _ = res.compile();
        }
    }
}
