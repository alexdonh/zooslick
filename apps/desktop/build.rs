//! Puts the icon into the Windows program. GPUI looks for number 1.

fn main() {
    println!("cargo::rerun-if-changed=icon.rc");
    println!("cargo::rerun-if-changed=assets/app-icon/icon.ico");
    #[cfg(windows)]
    embed_resource::compile("icon.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
