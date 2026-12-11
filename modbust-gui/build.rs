//! Embeds the application icon into the Windows executable, which is what
//! Explorer shows for `modbust-gui.exe`. The taskbar icon comes from the window
//! icon at runtime; this covers the file itself.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_windows_icon();
}

#[cfg(windows)]
fn embed_windows_icon() {
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "modbust")
        .set("FileDescription", "modbust MODBUS/TCP master")
        .compile()
        .expect("failed to embed the Windows icon");
}

#[cfg(not(windows))]
fn embed_windows_icon() {}
