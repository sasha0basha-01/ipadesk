//! Приложения, удалённые из App Store: их нет в поиске и покупках, нужен ID.

use crate::model::HiddenApp;
use std::path::{Path, PathBuf};

pub fn builtin() -> Vec<HiddenApp> {
    [
        (492224193, "СберБанк (оригинал)", "ru.sberbank.onlineiphone", "12.15.0 работает на iOS 27.3"),
        (455652438, "Тинькофф (оригинал)", "ru.tcsbank.mobileclient", "6.13.5 работает на iOS 27.3"),
        (353127685, "Альфа-Банк (оригинал)", "com.alfabank.app", "12.14.1, март 2022"),
        (555970430, "Альфа-Бизнес (оригинал)", "com.alfabank.alfabusiness", "12.3.1, апрель 2022"),
        (6769745089, "Семейный Онлайн (Сбер)", "", "июнь 2026"),
        (6836889555, "Вслед (Сбер)", "", "декабрь 2026"),
        (6827105501, "Strata Archeology (Т-Банк)", "", "декабрь 2026"),
        (6755696667, "Life Compass (Альфа-Банк)", "", "декабрь 2026"),
    ]
    .into_iter()
    .map(|(id, name, bundle, note)| HiddenApp {
        id,
        name: name.into(),
        bundle_id: bundle.into(),
        note: note.into(),
    })
    .collect()
}

pub fn default_path() -> PathBuf {
    home().join("Library/Application Support/ipadesk/catalog.json")
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

pub fn load(path: &Path) -> Result<Vec<HiddenApp>, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("Каталог {} повреждён: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Каталог не читается: {e}")),
    }
}

pub fn save(path: &Path, apps: &[HiddenApp]) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(apps)?)
    };
    write().map_err(|e| format!("Каталог не сохранён: {e}"))
}
