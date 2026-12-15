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
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/menu.slint", config)
        .expect("failed to compile menu.slint");
}
