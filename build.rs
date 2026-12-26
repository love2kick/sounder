//! Put the icon, the manifest and the version data into the Windows program file.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/icon/sounder.ico");
    println!("cargo::rerun-if-changed=assets/windows/sounder.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let result = winresource::WindowsResource::new()
        .set_icon("assets/icon/sounder.ico")
        .set_manifest_file("assets/windows/sounder.manifest")
        // Windows shows this text as the name of the program.
        .set("FileDescription", "Sounder")
        .set("ProductName", "Sounder")
        .set("OriginalFilename", "sounder.exe")
        .compile_for("sounder");
    // Without a resource compiler the program works, but its file has no icon and no manifest.
    // On other systems this is usual: there, a build for Windows is a type check.
    if let Err(error) = result
        && cfg!(windows)
    {
        println!("cargo::warning=no icon and no manifest in the program file: {error}");
    }
}
