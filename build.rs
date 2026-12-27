//! Embeds the icon (resource 1) in the Windows binaries.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Classic Screensavers")
            .compile()
            .expect("could not embed the icon");
    }
}
