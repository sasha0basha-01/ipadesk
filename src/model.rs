//! Типы данных и разбор вывода ipatool / ideviceinstaller.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StoreApp {
    pub id: u64,
    #[serde(rename = "bundleID", default)]
    pub bundle_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub price: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstalledApp {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub udid: String,
    pub name: String,
    pub ios: String,
    /// Подключён только по Wi-Fi, без кабеля.
    pub wireless: bool,
    /// Разрешён ли на iPhone доступ по Wi-Fi; None, если узнать не удалось.
    pub wifi_allowed: Option<bool>,
}

/// Объединяет списки idevice_id. Если iPhone виден обоими путями, выбирается кабель.
pub fn merge_links(usb: &str, network: &str) -> Vec<(String, bool)> {
    let ids = |s: &str| -> Vec<String> {
        s.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
    };
    let mut links: Vec<(String, bool)> = Vec::new();
    for (list, wireless) in [(ids(usb), false), (ids(network), true)] {
        for udid in list {
            if !links.iter().any(|(known, _)| *known == udid) {
                links.push((udid, wireless));
            }
        }
    }
    links
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchasePage {
    pub apps: Vec<StoreApp>,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VersionInfo {
    pub external_id: String,
    pub version: String,
    pub date: String,
}

/// Приложение, которого нет в поиске и покупках App Store, но ID известен.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HiddenApp {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub bundle_id: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStatus {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
}

pub fn install_status(store: &StoreApp, installed: &[InstalledApp]) -> InstallStatus {
    match installed.iter().find(|a| a.bundle_id == store.bundle_id) {
        None => InstallStatus::NotInstalled,
        Some(a) if compare_versions(&a.version, &store.version) == Ordering::Less => {
            InstallStatus::UpdateAvailable
        }
        Some(_) => InstallStatus::UpToDate,
    }
}

/// Сравнивает версии по числовым частям: 6.9 < 6.13.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parts = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>())
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    (0..a.len().max(b.len()))
        .map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)))
        .find(|o| *o != Ordering::Equal)
        .unwrap_or(Ordering::Equal)
}

/// ipatool пишет JSON построчно. Возвращает последний объект либо текст ошибки.
pub fn parse_ipatool(output: &str) -> Result<serde_json::Value, String> {
    let last = output
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
        .filter(serde_json::Value::is_object)
        .last()
        .ok_or_else(|| format!("ipatool ответил непонятно: {}", tail(output)))?;
    match last.get("error").and_then(|e| e.as_str()) {
        Some(e) => Err(explain_error(e)),
        None => Ok(last),
    }
}

pub fn explain_error(raw: &str) -> String {
    let low = raw.to_lowercase();
    let known = [
        ("license is required", "У этого Apple ID нет прав на приложение"),
        ("license already exists", "Права на приложение уже есть"),
        ("token is expired", "Вход в Apple ID устарел, войдите заново"),
        ("failed to get account", "Вход в Apple ID не выполнен"),
        ("app not found", "Приложение не найдено в App Store"),
        ("invalid credentials", "Неверный Apple ID или пароль"),
        ("applicationverificationfailed", "iPhone отклонил подпись приложения"),
        ("packageextractionfailed", "Пакет повреждён, iPhone не смог его распаковать"),
        ("no device found", "iPhone не подключён или не нажато «Доверять»"),
        ("could not connect to lockdownd", "Разблокируйте iPhone и нажмите «Доверять»"),
    ];
    known
        .iter()
        .find(|(k, _)| low.contains(k))
        .map(|(_, ru)| (*ru).to_owned())
        .unwrap_or_else(|| {
            let error = raw.lines().rev().find(|l| l.contains("ERROR"));
            error.unwrap_or(raw).trim().to_owned()
        })
}

pub fn parse_store_apps(v: &serde_json::Value) -> Result<PurchasePage, String> {
    let apps: Vec<StoreApp> = match v.get("apps") {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(a) => serde_json::from_value(a.clone()).map_err(|e| e.to_string())?,
    };
    let total = v
        .get("totalCount")
        .and_then(serde_json::Value::as_u64)
        .map_or(apps.len(), |n| n as usize);
    Ok(PurchasePage { apps, total })
}

/// ID версий, новые первыми.
pub fn parse_version_ids(v: &serde_json::Value) -> Vec<String> {
    let mut ids: Vec<String> = v
        .get("externalVersionIdentifiers")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    ids.sort_by_key(|s| std::cmp::Reverse(s.parse::<u64>().unwrap_or(0)));
    ids
}

pub fn parse_installed(xml: &[u8]) -> Result<Vec<InstalledApp>, String> {
    let list = plist::Value::from_reader_xml(xml).map_err(|e| e.to_string())?;
    let list = list.into_array().ok_or("список приложений имеет неожиданный формат")?;
    let mut apps: Vec<InstalledApp> = list
        .into_iter()
        .filter_map(plist::Value::into_dictionary)
        .filter_map(|d| {
            let get = |k: &str| d.get(k).and_then(|v| v.as_string()).map(str::to_owned);
            let bundle_id = get("CFBundleIdentifier")?;
            Some(InstalledApp {
                name: get("CFBundleDisplayName").unwrap_or_else(|| bundle_id.clone()),
                version: get("CFBundleShortVersionString").unwrap_or_default(),
                bundle_id,
            })
        })
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    Ok(apps)
}

/// Процент из строк вида "Install: CopyingFile (40%)".
pub fn parse_percent(line: &str) -> Option<f32> {
    let end = line.rfind("%)")?;
    let start = line[..end].rfind('(')?;
    line[start + 1..end].trim().parse::<f32>().ok().map(|p| p / 100.0)
}

/// Принимает числовой ID или ссылку apps.apple.com/.../id123456789.
pub fn parse_app_id(input: &str) -> Option<u64> {
    let s = input.trim();
    if let Ok(id) = s.parse() {
        return Some(id);
    }
    let re = regex::Regex::new(r"/id(\d{6,})").expect("корректное выражение");
    re.captures(s)?.get(1)?.as_str().parse().ok()
}

pub fn tail(s: &str) -> String {
    let t = s.trim();
    let n = t.chars().count();
    t.chars().skip(n.saturating_sub(300)).collect()
}
