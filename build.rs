//! Puts the icon and the name into the exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon/app.ico").set("FileDescription", "Zenbook Control").set("ProductName", "Zenbook Control");
        r.compile().expect("icon");
    }
}
