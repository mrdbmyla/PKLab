const LOADER: &str = "LIBRARY WebView2Loader.dll
EXPORTS
CompareBrowserVersions
CreateCoreWebView2Environment
CreateCoreWebView2EnvironmentWithOptions
GetAvailableCoreWebView2BrowserVersionString
GetAvailableCoreWebView2BrowserVersionStringWithOptions
";

fn delay_loader() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    let (names, library) = (out.join("loader.def"), out.join("libWebView2Loader.dll.a"));
    let made = std::fs::write(&names, LOADER).and_then(|()| {
        let mut tool = std::process::Command::new("dlltool");
        tool.arg("-d").arg(&names).arg("-y").arg(&library).status()
    });
    if !made.is_ok_and(|status| status.success()) {
        println!("cargo::error=dlltool : import différé de WebView2Loader.dll impossible");
    }
    println!("cargo::rustc-link-search=native={}", out.display());
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/app_icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        delay_loader();
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/app_icon.ico")
        .set("ProductName", "PKLab")
        .set("FileDescription", "PKLab")
        .set("InternalName", "PKLab")
        .set("OriginalFilename", "PKLab.exe")
        .set("CompanyName", "Mourad (github.com/mrdbmyla)")
        .set("LegalCopyright", "© 2026 Mourad. Tous droits réservés.");
    if let Err(error) = resource.compile() {
        println!("cargo::error=icône et version de l'exécutable : {error}");
    }
}
