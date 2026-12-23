//! Номера App Store из резервных копий iPhone на этом Mac.
//! Нужен только открытый файл `Info.plist`: список приложений лежит в нём
//! даже у зашифрованных копий. Сами данные копий не читаются.

use crate::model::{store_id, HiddenApp, FOUND_IN_BACKUP};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// iMazing хранит старые версии копий глубже, чем Finder.
const DEPTH: usize = 5;
/// `.tmp` остаётся от копии, которую прервали.
const INFO: [&str; 2] = ["Info.plist", "Info.plist.tmp"];

#[derive(Default, Debug)]
pub struct Found {
    pub apps: Vec<HiddenApp>,
    /// Сколько копий удалось прочитать.
    pub copies: usize,
    /// macOS не пустила в одну из папок.
    pub denied: bool,
}

pub fn default_folders(home: &Path) -> Vec<PathBuf> {
    let support = home.join("Library/Application Support");
    vec![support.join("MobileSync/Backup"), support.join("iMazing/Backups")]
}

pub fn read(folders: &[PathBuf]) -> Found {
    let mut found = Found::default();
    for folder in folders {
        walk(folder, DEPTH, &mut found);
    }
    found
}

fn walk(dir: &Path, depth: usize, found: &mut Found) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            found.denied |= e.kind() == ErrorKind::PermissionDenied;
            return;
        }
    };
    let (mut infos, mut folders) = (Vec::new(), Vec::new());
    for entry in entries.flatten() {
        let name = entry.file_name();
        if INFO.iter().any(|i| name == *i) {
            infos.push(entry.path());
        } else if entry.file_type().is_ok_and(|t| t.is_dir()) {
            folders.push(entry.path());
        }
    }
    if !infos.is_empty() {
        for info in infos {
            match std::fs::read(&info) {
                Ok(raw) => {
                    if let Some(apps) = parse_info(&raw) {
                        found.copies += 1;
                        let new = apps.into_iter().filter(|a| !found.apps.iter().any(|f| f.id == a.id));
                        let new: Vec<_> = new.collect();
                        found.apps.extend(new);
                    }
                }
                Err(e) => found.denied |= e.kind() == ErrorKind::PermissionDenied,
            }
        }
        // Внутри копии только её данные, это сотни тысяч файлов.
        return;
    }
    if depth > 0 {
        for folder in folders {
            walk(&folder, depth - 1, found);
        }
    }
}

/// `None`: это не описание копии iPhone.
pub fn parse_info(raw: &[u8]) -> Option<Vec<HiddenApp>> {
    let info = plist::Value::from_reader(std::io::Cursor::new(raw)).ok()?.into_dictionary()?;
    let apps = info.get("Applications")?.as_dictionary()?;
    Some(
        apps.iter()
            .filter_map(|(bundle_id, app)| {
                let (id, name) = store_id(app.as_dictionary()?.get("iTunesMetadata")?.as_data()?)?;
                Some(HiddenApp {
                    id,
                    name: name.unwrap_or_else(|| bundle_id.clone()),
                    bundle_id: bundle_id.clone(),
                    note: FOUND_IN_BACKUP.into(),
                })
            })
            .collect(),
    )
}
