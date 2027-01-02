use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=../../assets/walldeck.ico");
    println!("cargo::rerun-if-env-changed=CARGO_PKG_VERSION");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let major = std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
        let minor = std::env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into());
        let patch = std::env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
        let version = std::env::var("CARGO_PKG_VERSION")
            .unwrap_or_else(|_| "0.0.0".into())
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let manifest_dir =
            PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
        let icon_file = manifest_dir
            .join("..")
            .join("..")
            .join("assets")
            .join("walldeck.ico");
        assert!(
            icon_file.is_file(),
            "missing Windows icon asset: {}",
            icon_file.display()
        );
        let icon_path = icon_file
            .to_string_lossy()
            .replace('\\', "/")
            .replace('"', "\\\"");

        let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
        // Do not embed an RT_MANIFEST (type 24, ID 1) here: gpui.lib already embeds
        // the Windows application manifest, and adding a second one fails linking with CVT1100.
        let rc_path = out_dir.join("walldeck.rc");
        let rc_content = format!(
            r#"#pragma code_page(65001)

1 ICON "{icon_path}"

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
