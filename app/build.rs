//! Puts the icon into the Windows program, so Explorer and the taskbar show it before the window opens.

fn main() {
    println!("cargo:rerun-if-changed=assets/silverfox.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("assets/silverfox.ico").compile().expect("the program's icon could not be added");
    }
}
