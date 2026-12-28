use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use app_core::CoreError;

pub(crate) fn save_download_copy(
    source: &Path,
    downloads_dir: &Path,
    title: &str,
) -> Result<PathBuf, CoreError> {
    fs::create_dir_all(downloads_dir)?;

    let stem = safe_file_stem(title);
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let extension = match extension.as_deref() {
        Some("jpg" | "jpeg") => "jpg",
        Some("png") => "png",
        Some("webp") => "webp",
        _ => "jpg",
    };
    let mut source_file = File::open(source)?;

    for suffix in 1u32..=u32::MAX {
        let file_name = if suffix == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({suffix}).{extension}")
        };
        let destination = downloads_dir.join(file_name);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination);

        let mut destination_file = match file {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        };

        let copy_result = io::copy(&mut source_file, &mut destination_file)
            .and_then(|_| destination_file.flush())
            .and_then(|_| destination_file.sync_all());
        if let Err(error) = copy_result {
            drop(destination_file);
            let _ = fs::remove_file(&destination);
            return Err(error.into());
        }

        return Ok(destination);
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a unique download name",
    )
    .into())
}

fn safe_file_stem(title: &str) -> String {
    let stem = title
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    let stem = stem.trim().trim_end_matches('.').trim();
    if stem.is_empty() {
        return "Wallpaper".to_string();
    }

    let base_name = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
    let is_reserved = matches!(base_name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base_name.len() == 4
            && (base_name.starts_with("COM") || base_name.starts_with("LPT"))
            && base_name.as_bytes()[3].is_ascii_digit());
    if is_reserved {
        format!("_{stem}")
    } else {
        stem.to_string()
    }
}
