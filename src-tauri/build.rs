fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let mut build = cc::Build::new();
    match os.as_str() {
        "windows" => {
            build
                .file("native/windows.c")
                .file("native/panel_windows.c")
                .compile("stick_clip");
            for lib in ["user32", "gdi32", "imm32"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        "macos" => {
            build
                .file("native/macos.m")
                .file("native/macos_watch.m")
                .file("native/panel_macos.m")
                .flag("-fobjc-arc")
                .flag("-fblocks")
                .compile("stick_clip");
            for framework in ["AppKit", "Carbon", "ApplicationServices", "QuartzCore"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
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
