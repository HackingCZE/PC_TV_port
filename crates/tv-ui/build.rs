fn main() {
    // WSL development can use an unpacked Ubuntu package without root access.
    // Standard Debian installations link to the system libmpv-dev instead.
    if let Some(home) = std::env::var_os("HOME") {
        let lib =
            std::path::PathBuf::from(home).join(".cache/pc-tv-port/media/usr/lib/x86_64-linux-gnu");
        if lib.join("libmpv.so").is_file() {
            println!("cargo:rustc-link-search=native={}", lib.display());
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
        }
    }
    // Ship the same catalogs with the ISO, standalone binaries and source updates.
    let mut catalogs = String::from("&[\n");
    println!("cargo:rerun-if-changed=locales");
    for file in std::fs::read_dir("locales").unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let code = path.file_stem().unwrap().to_str().unwrap();
            if !matches!(code, "cs" | "en") {
                let path = path.canonicalize().unwrap();
                catalogs.push_str(&format!("({code:?}, include_bytes!({path:?}) as &[u8]),\n"));
            }
        }
    }
    catalogs.push(']');
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("catalogs.rs"), catalogs).unwrap();

    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/menu.slint", config)
        .expect("failed to compile menu.slint");
}
