fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let mut build = cc::Build::new();
    match os.as_str() {
        "windows" => {
            build.file("native/windows.c").compile("stick_clip");
            println!("cargo:rustc-link-lib=user32");
        }
        "macos" => {
            build
                .file("native/macos.m")
                .flag("-fobjc-arc")
                .flag("-fblocks")
                .compile("stick_clip");
            println!("cargo:rustc-link-lib=framework=AppKit");
        }
        "linux" => {
            let gtk = pkg_config::Config::new()
                .probe("gtk+-3.0")
                .expect("Install GTK 3 development headers");
            build
                .includes(gtk.include_paths)
                .file("native/linux.c")
                .compile("stick_clip");
        }
        "ios" => {
            build
                .file("native/ios.m")
                .flag("-fobjc-arc")
                .flag("-fblocks")
                .compile("stick_share");
            println!("cargo:rustc-link-lib=framework=UIKit");
        }
        _ => {}
    }
    println!("cargo:rerun-if-changed=native");
    tauri_build::build()
}
