fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // rust-i18n reads these at compile time and cargo doesn't know it.
    println!("cargo:rerun-if-changed=locales");
    // `cfg` is about the machine that builds, the variable about the one it builds for.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        println!("cargo:rerun-if-changed=../../assets/favicon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/favicon.ico");
        // What Windows shows as the name, in the Task Manager for example. Else it is the package's.
        res.set("ProductName", "Vopre");
        res.set("FileDescription", "Vopre");
        res.compile()
            .expect("failed to embed Windows icon resource");
    }
}
