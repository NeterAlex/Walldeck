use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/walldeck.ico");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let major = std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
        let minor = std::env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into());
        let patch = std::env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
        let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
        let manifest_dir =
            PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
        let icon_path = manifest_dir
            .join("..")
            .join("..")
            .join("assets")
            .join("walldeck.ico")
            .to_string_lossy()
            .replace('\\', "/");

        let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
        // Intentionally omit dpiAware/dpiAwareness so gpui-kit manages DPI scaling itself.
        let manifest_path = out_dir.join("walldeck.manifest");
        let manifest_content = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;
        std::fs::write(&manifest_path, manifest_content)
            .expect("failed to write generated walldeck.manifest");
        let manifest_rc_path = manifest_path.to_string_lossy().replace('\\', "/");

        let rc_path = out_dir.join("walldeck.rc");
        let rc_content = format!(
            r#"#pragma code_page(65001)

1 ICON "{icon_path}"
1 24 "{manifest_rc_path}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Walldeck - Windows 11 Wallpaper Manager\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "walldeck.exe\0"
            VALUE "LegalCopyright", "Copyright (c) 2026 NeterAlex\0"
            VALUE "OriginalFilename", "walldeck.exe\0"
            VALUE "ProductName", "Walldeck\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        );
        std::fs::write(&rc_path, rc_content).expect("failed to write generated walldeck.rc");
        embed_resource::compile(&rc_path, embed_resource::NONE)
            .manifest_optional()
            .expect("failed to embed Walldeck Windows resources");
    }
}
