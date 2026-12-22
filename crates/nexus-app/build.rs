//! Puts the app icon and the version into the exe's resources. gpui gives
//! every window icon resource 1; Explorer, the taskbar and shortcuts show it.

use std::path::PathBuf;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = dir.join("assets").join("app.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=build.rs");

    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts: Vec<String> = version.split(['.', '-', '+']).take(3).map(|p| p.parse::<u16>().unwrap_or(0).to_string()).collect();
    parts.resize(4, "0".into());
    let numeric = parts.join(",");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "NexusFX"
      VALUE "FileDescription", "NexusFX-rs"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "nexus-app"
      VALUE "OriginalFilename", "nexus-fx-rs.exe"
      VALUE "ProductName", "NexusFX-rs"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "\\\\"),
    );
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("nexus-app.rc");
    std::fs::write(&out, rc).unwrap();
    // The test binaries carry it too, so a test can check it is there.
    embed_resource::compile_for_everything(&out, embed_resource::NONE).manifest_optional().unwrap();
}
