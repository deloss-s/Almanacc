//! Attachments on their way out of the app.

use std::{
    fs,
    path::{Path, PathBuf},
};

use almanacc_core::{Error, Result, mime::File};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

/// Kinds of files that only show something. All others could run a program, so they are not opened
/// right away.
const HARMLESS: &[&str] = &[
    "bmp", "csv", "doc", "docx", "gif", "heic", "ics", "jpeg", "jpg", "json", "key", "log", "m4a",
    "md", "mov", "mp3", "mp4", "numbers", "odp", "ods", "odt", "pages", "pdf", "png", "ppt",
    "pptx", "rtf", "tif", "tiff", "txt", "vcf", "wav", "webp", "xls", "xlsx", "zip",
];

pub fn save(app: &AppHandle, file: &File) -> Result<PathBuf> {
    let directory = app
        .path()
        .download_dir()
        .map_err(|_| Error::Invalid("this device has no downloads folder"))?;
    write(&directory, file)
}

/// Lets the user choose where to save an exported file. Returns the place, or nothing if the user
/// changed their mind.
pub async fn export(app: &AppHandle, file: &File) -> Result<Option<String>> {
    let name = safe_name(&file.name);
    #[cfg(target_os = "android")]
    return tauri_plugin_almanacc_android::save_file(
        app,
        &name,
        &String::from_utf8_lossy(&file.content),
    )
    .await
    .map_err(Error::Provider);
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;

        let mut dialog = app.dialog().file().set_file_name(&name);
        if let Some((_, ending)) = name.rsplit_once('.') {
            dialog = dialog.add_filter(ending.to_uppercase(), &[ending]);
        }
        if let Ok(downloads) = app.path().download_dir() {
            dialog = dialog.set_directory(downloads);
        }
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        let (sender, chosen) = tokio::sync::oneshot::channel();
        dialog.save_file(move |path| {
            let _ = sender.send(path);
        });
        let Some(path) = chosen.await.ok().flatten() else {
            return Ok(None);
        };
        let path = path
            .into_path()
            .map_err(|_| Error::Invalid("this place is not a folder on this computer"))?;
        // The system has asked before it replaces a file.
        fs::write(&path, &file.content)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    }
}

pub fn open(app: &AppHandle, file: &File) -> Result<()> {
    let ending = file
        .name
        .rsplit_once('.')
        .map(|(_, ending)| ending.to_lowercase());
    let opener = app.opener();
    let failed = |error: tauri_plugin_opener::Error| Error::Provider(error.to_string());
    if ending.is_some_and(|ending| HARMLESS.contains(&ending.as_str())) {
        let directory = app
            .path()
            .app_cache_dir()
            .map_err(|_| Error::Invalid("this device has no folder for temporary files"))?
            .join("opened");
        fs::create_dir_all(&directory)?;
        let path = write(&directory, file)?;
        opener
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(failed)
    } else {
        let path = save(app, file)?;
        opener.reveal_item_in_dir(path).map_err(failed)
    }
}

/// Deletes the copies that were made for opening.
pub fn clean(app: &AppHandle) {
    if let Ok(directory) = app.path().app_cache_dir() {
        let _ = fs::remove_dir_all(directory.join("opened"));
    }
}

/// Never replaces a file: a number is added to the name instead.
fn write(directory: &Path, file: &File) -> Result<PathBuf> {
    let name = safe_name(&file.name);
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, format!(".{ending}")),
        _ => (name.as_str(), String::new()),
    };
    for number in 0..10_000 {
        let path = directory.join(match number {
            0 => name.clone(),
            number => format!("{stem} ({number}){ending}"),
        });
        let created = fs::File::options().write(true).create_new(true).open(&path);
        match created {
            Ok(mut target) => {
                std::io::Write::write_all(&mut target, &file.content)?;
                mark_as_downloaded(&path);
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(Error::Invalid("the folder has too many files of this name"))
}

/// The sender chooses the name, so nothing in it may have a special meaning.
fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(150)
        .collect();
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        "attachment".into()
    } else {
        name.into()
    }
}

/// Lets the system warn before it runs a file that came by mail.
fn mark_as_downloaded(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", "0083;00000000;Almanacc;"])
        .arg(path)
        .status();
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_never_replaces_another_or_leaves_its_folder() {
        let directory = std::env::temp_dir().join(almanacc_core::random_id());
        fs::create_dir(&directory).unwrap();
        let file = |name: &str| File {
            name: name.into(),
            kind: String::new(),
            content: b"x".into(),
        };
        let names = ["a.pdf", "a.pdf", "../../b", "..", "C:\\c\u{0}"].map(|name| {
            let path = write(&directory, &file(name)).unwrap();
            assert_eq!(path.parent(), Some(directory.as_path()));
            path.file_name().unwrap().to_string_lossy().into_owned()
        });
        assert_eq!(
            names,
            ["a.pdf", "a (1).pdf", "_.._b", "attachment", "C__c_"]
        );
        fs::remove_dir_all(directory).unwrap();
    }
}
