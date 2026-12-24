fn main() {
    println!("cargo::rerun-if-changed=assets/app_icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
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
