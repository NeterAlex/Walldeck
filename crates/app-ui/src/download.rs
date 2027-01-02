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
    let extension = match source.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("png") => "png",
        Some(ext) if ext.eq_ignore_ascii_case("webp") => "webp",
        _ => "jpg",
    };
    let mut source_file = File::open(source)?;

    const MAX_SUFFIX_ATTEMPTS: u32 = 10_000;
    for suffix in 1u32..=MAX_SUFFIX_ATTEMPTS {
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
            if let Err(remove_err) = fs::remove_file(&destination) {
                tracing::warn!(
                    path = %destination.display(),
                    error = %remove_err,
                    "failed to remove incomplete download copy"
                );
            }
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

const MAX_STEM_UTF16_UNITS: usize = 100;

fn is_bidi_format_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn truncate_utf16_units(input: &str, max_units: usize) -> &str {
    let mut units = 0usize;
    let mut end = 0usize;
    for (idx, ch) in input.char_indices() {
        let next = units + ch.len_utf16();
        if next > max_units {
            break;
        }
        units = next;
        end = idx + ch.len_utf8();
    }
    &input[..end]
}

fn safe_file_stem(title: &str) -> String {
    let stem = title
        .chars()
        .filter(|character| !is_bidi_format_char(*character))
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
    let stem = truncate_utf16_units(stem.trim(), MAX_STEM_UTF16_UNITS)
        .trim()
        .trim_end_matches('.')
        .trim();
    if stem.is_empty() {
        return "Wallpaper".to_string();
    }

    let base_name = stem.split('.').next().unwrap_or(stem).trim();
    let is_reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|name| base_name.eq_ignore_ascii_case(name))
        || (base_name.len() == 4
            && base_name
                .get(..3)
                .is_some_and(|p| p.eq_ignore_ascii_case("COM") || p.eq_ignore_ascii_case("LPT"))
            && base_name
                .as_bytes()
                .get(3)
                .is_some_and(|b| matches!(b, b'1'..=b'9')));
    if is_reserved {
        let capped = truncate_utf16_units(stem, MAX_STEM_UTF16_UNITS - 1)
            .trim_end_matches(|c: char| c.is_whitespace() || c == '.');
        format!("_{capped}")
    } else {
        stem.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_reserved_bidi_and_overlong_titles() {
        assert_eq!(safe_file_stem("CON .jpg"), "_CON .jpg");
        assert_eq!(safe_file_stem("nul"), "_nul");
        assert_eq!(safe_file_stem("COM1.png"), "_COM1.png");
        assert_eq!(safe_file_stem("LPT9"), "_LPT9");
        assert_eq!(safe_file_stem("COM0"), "COM0");
        assert_eq!(safe_file_stem("LPT0"), "LPT0");
        let long_reserved = format!("CON.{}", "壁".repeat(120));
        let safe_reserved = safe_file_stem(&long_reserved);
        assert!(safe_reserved.starts_with("_CON."));
        assert!(safe_reserved.encode_utf16().count() <= MAX_STEM_UTF16_UNITS);
        assert_eq!(safe_file_stem("a\u{202E}gpj.exe"), "agpj.exe");
        assert_eq!(safe_file_stem("   ...   "), "Wallpaper");
        let long = "壁".repeat(120);
        let safe = safe_file_stem(&long);
        assert!(safe.encode_utf16().count() <= MAX_STEM_UTF16_UNITS);
    }
}
