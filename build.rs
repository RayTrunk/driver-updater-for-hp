//! Icon und zweisprachige Dateieigenschaften für Windows. Version, Autor und Lizenz kommen aus Cargo.toml.

use std::env::var;
use std::path::Path;

/// Windows zeigt den Block, der zur Anzeigesprache passt.
fn version_block(language: &str, code: &str, description: &str, copyright: &str) -> String {
    let version = var("CARGO_PKG_VERSION").unwrap_or_default();
    let author = var("CARGO_PKG_AUTHORS").unwrap_or_default();
    let numbers = version.replace('.', ",");
    format!(
        r#"
LANGUAGE {language}
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
{{
  BLOCK "StringFileInfo"
  {{
    BLOCK "{code}04b0"
    {{
      VALUE "FileDescription", "{description}"
      VALUE "ProductName", "driver-updater-for-hp"
      VALUE "CompanyName", "{author}"
      VALUE "LegalCopyright", "© 2026 {author}, {copyright}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "InternalName", "drivercli"
      VALUE "OriginalFilename", "drivercli.exe"
    }}
  }}
  BLOCK "VarFileInfo"
  {{
    VALUE "Translation", 0x{code}, 0x04b0
  }}
}}
"#
    )
}

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/drivercli.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let license = var("CARGO_PKG_LICENSE").unwrap_or_default();
    let icon = std::path::absolute("assets/drivercli.ico")?.display().to_string().replace('\\', "/");
    let content = [
        "#pragma code_page(65001)\n".into(),
        format!("LANGUAGE 0, 0\n1 ICON \"{icon}\"\n"),
        version_block("7, 1", "0407", "Treiber für HP-Geräte installieren (inoffiziell)", &format!("{license}-Lizenz")),
        version_block("9, 1", "0409", "Driver installer for HP devices (unofficial)", &format!("{license} License")),
    ]
    .concat();
    let file = Path::new(&var("OUT_DIR").unwrap_or_default()).join("drivercli.rc");
    std::fs::write(&file, content)?;
    winresource::WindowsResource::new().set_resource_file(&file.to_string_lossy()).compile()
}
