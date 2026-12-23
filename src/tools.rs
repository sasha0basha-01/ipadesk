//! Операции с App Store (ipatool) и iPhone (libimobiledevice).

use crate::backups;
use crate::model::*;
use crate::process::{run, Output};
use crate::wifi;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

const QUICK: Duration = Duration::from_secs(60);
/// Спящий iPhone по Wi-Fi может не ответить, долго ждать незачем.
const CONNECT: Duration = Duration::from_secs(8);
const LONG: Duration = Duration::from_secs(60 * 60);
const PAGE: usize = 100;
const LOOKUP: usize = 100;
/// Приложение считается удалённым, если его нет ни в одном из этих магазинов.
const STORES: [&str; 2] = ["ru", "us"];
const KEYCHAIN_PAUSES: [Duration; 3] =
    [Duration::from_millis(300), Duration::from_millis(700), Duration::from_millis(1500)];
pub const DAMAGED: &str = "Пакет повреждён";

fn ipatool(args: &[&str], limit: Duration, mut tick: impl FnMut(&str)) -> Result<serde_json::Value, String> {
    let mut all = args.to_vec();
    all.extend(["--non-interactive", "--format", "json"]);
    retry_keychain(|| parse_ipatool(&run("ipatool", &all, limit, &mut tick)?.text()))
}

/// Одновременные запуски ipatool иногда мешают друг другу записать сессию в связку ключей.
pub fn retry_keychain<T>(mut action: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for pause in KEYCHAIN_PAUSES {
        match action() {
            Err(e) if e.contains("already exists in the keychain") => std::thread::sleep(pause),
            other => return other,
        }
    }
    action()
}

fn check(out: Output) -> Result<Output, String> {
    if out.ok { Ok(out) } else { Err(explain_error(&tail(&out.text()))) }
}

pub fn account() -> Result<Account, String> {
    let v = ipatool(&["auth", "info"], QUICK, |_| {})?;
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    Ok(Account { email: get("email"), name: get("name") })
}

pub fn logout() -> Result<(), String> {
    ipatool(&["auth", "revoke"], QUICK, |_| {}).map(|_| ())
}

pub fn purchases() -> Result<Vec<StoreApp>, String> {
    let mut apps: Vec<StoreApp> = Vec::new();
    for page in 1.. {
        let v = ipatool(
            &["list-purchases", "--platform", "iphone", "-l", &PAGE.to_string(), "-p", &page.to_string()],
            QUICK,
            |_| {},
        )?;
        let p = parse_store_apps(&v)?;
        let got = p.apps.len();
        apps.extend(p.apps);
        if got < PAGE || apps.len() >= p.total {
            break;
        }
    }
    Ok(apps)
}

pub fn search(term: &str) -> Result<Vec<StoreApp>, String> {
    // "--" не даёт запросу вида "-x" стать параметром.
    let out = run(
        "ipatool",
        &["search", "-l", "25", "--non-interactive", "--format", "json", "--", term],
        QUICK,
        |_| {},
    )?;
    parse_store_apps(&parse_ipatool(&out.text())?).map(|p| p.apps)
}

pub fn version_ids(app_id: u64) -> Result<Vec<String>, String> {
    let v = ipatool(&["list-versions", "-i", &app_id.to_string()], QUICK, |_| {})?;
    Ok(parse_version_ids(&v))
}

pub fn version_info(app_id: u64, external_id: &str) -> Result<VersionInfo, String> {
    let v = ipatool(
        &["get-version-metadata", "-i", &app_id.to_string(), "--external-version-id", external_id],
        QUICK,
        |_| {},
    )?;
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    Ok(VersionInfo {
        external_id: external_id.to_owned(),
        version: get("displayVersion"),
        date: get("releaseDate").chars().take(10).collect(),
    })
}

/// Скачивает IPA. `progress` получает число уже записанных байт.
pub fn download(
    app_id: u64,
    external_id: Option<&str>,
    get_license: bool,
    to: &Path,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let id = app_id.to_string();
    let path = to.to_str().ok_or("недопустимый путь")?;
    let mut args = vec!["download", "-i", &id, "-o", path];
    if let Some(v) = external_id {
        args.extend(["--external-version-id", v]);
    }
    if get_license {
        args.push("--purchase");
    }
    let tmp = PathBuf::from(format!("{path}.tmp"));
    let parts = PathBuf::from(format!("{path}.tmp.ipatool-parts"));
    ipatool(&args, LONG, |_| progress(bytes_on_disk(&tmp) + bytes_on_disk(&parts)))?;
    verify_ipa(to)
}

/// Место на диске: ipatool качает частями в отдельную папку, затем склеивает.
fn bytes_on_disk(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .map(|d| d.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.blocks() * 512).sum())
            .unwrap_or(0),
        Ok(m) => m.blocks() * 512,
        Err(_) => 0,
    }
}

/// Сверяет контрольные суммы архива до отправки на iPhone.
pub fn verify_ipa(ipa: &Path) -> Result<(), String> {
    let path = ipa.to_str().ok_or("недопустимый путь")?;
    if !ipa.is_file() {
        return Err("Файл IPA не найден".into());
    }
    let out = run("unzip", &["-tqq", path], LONG, |_| {})?;
    if out.ok { Ok(()) } else { Err(DAMAGED.into()) }
}

/// Повторяет действие один раз, если пакет повреждён или не распаковался.
pub fn retry_damaged(mut action: impl FnMut() -> Result<(), String>) -> Result<(), String> {
    match action() {
        Err(e) if e.contains(DAMAGED) => action(),
        other => other,
    }
}

/// Подключённые iPhone: UDID и признак «только по Wi-Fi».
pub fn links() -> Result<Vec<(String, bool)>, String> {
    let ids = |flag: &str| -> Result<String, String> {
        let out = check(run("idevice_id", &[flag], CONNECT, |_| {})?)?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    Ok(merge_links(&ids("-l")?, &ids("-n")?))
}

pub fn devices() -> Result<Vec<Device>, String> {
    Ok(links()?
        .into_iter()
        .map(|(udid, wireless)| {
            let info = |extra: &[&str]| {
                let mut args = address(&udid, wireless);
                args.extend(extra);
                run("ideviceinfo", &args, CONNECT, |_| {})
                    .ok()
                    .filter(|o| o.ok)
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                    .unwrap_or_default()
            };
            let name = info(&["-k", "DeviceName"]);
            let ios = info(&["-k", "ProductVersion"]);
            let wifi_allowed = info(&["-q", wifi::DOMAIN, "-k", wifi::KEY]).parse().ok();
            Device { name, ios, wireless, wifi_allowed, udid }
        })
        .collect())
}

fn address(udid: &str, wireless: bool) -> Vec<&str> {
    let mut args = vec!["-u", udid];
    if wireless {
        args.push("-n");
    }
    args
}

/// Способ связи проверяется перед каждым действием: кабель могли вынуть.
fn is_wireless(udid: &str) -> Result<bool, String> {
    links()?
        .into_iter()
        .find(|(known, _)| known == udid)
        .map(|(_, wireless)| wireless)
        .ok_or_else(|| "iPhone не виден: подключите кабель или разблокируйте его в той же сети Wi-Fi".into())
}

pub fn installed(udid: &str) -> Result<Vec<InstalledApp>, String> {
    let mut args = address(udid, is_wireless(udid)?);
    args.extend([
        "list", "--user", "--xml",
        "-a", "CFBundleIdentifier", "-a", "CFBundleDisplayName", "-a", "CFBundleShortVersionString",
    ]);
    parse_installed(&check(run("ideviceinstaller", &args, QUICK, |_| {})?)?.stdout)
}

/// Приложения с iPhone, которых больше нет в App Store и ещё нет в списке `known`.
pub fn scan_phone(udid: &str, known: &[HiddenApp]) -> Result<Vec<HiddenApp>, String> {
    let mut args = address(udid, is_wireless(udid)?);
    args.extend([
        "list", "--user", "--xml",
        "-a", "CFBundleIdentifier", "-a", "CFBundleDisplayName", "-a", "iTunesMetadata",
    ]);
    delisted(&parse_phone_store_ids(&check(run("ideviceinstaller", &args, QUICK, |_| {})?)?.stdout)?, known)
}

/// То же для резервных копий iPhone в указанных папках.
pub fn scan_backups(folders: &[PathBuf], known: &[HiddenApp]) -> Result<backups::Found, String> {
    let found = backups::read(folders);
    Ok(backups::Found { apps: delisted(&found.apps, known)?, ..found })
}

/// Оставляет приложения, которых нет ни в App Store, ни в `known`.
fn delisted(found: &[HiddenApp], known: &[HiddenApp]) -> Result<Vec<HiddenApp>, String> {
    let found = new_delisted(found, &[], known);
    let mut live = Vec::new();
    for page in found.chunks(LOOKUP) {
        let ids = page.iter().map(|h| h.id.to_string()).collect::<Vec<_>>().join(",");
        for country in STORES {
            let url = format!("https://itunes.apple.com/lookup?country={country}&id={ids}");
            let out = check(run("curl", &["-sSf", "-m", "30", &url], QUICK, |_| {})?)?;
            live.extend(parse_lookup(&String::from_utf8_lossy(&out.stdout))?);
        }
    }
    Ok(new_delisted(&found, &live, &[]))
}

pub fn install(udid: &str, ipa: &Path, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let path = ipa.to_str().ok_or("недопустимый путь")?;
    let mut args = address(udid, is_wireless(udid)?);
    args.extend(["install", path]);
    let out = run("ideviceinstaller", &args, LONG, |chunk| {
        if let Some(p) = chunk.split(['\r', '\n']).filter_map(parse_percent).last() {
            progress(p);
        }
    })?;
    let out = check(out)?;
    let text = out.text();
    // Некоторые отказы iPhone приходят с кодом выхода 0.
    if text.contains("Install: Complete") { Ok(()) } else { Err(explain_error(&tail(&text))) }
}
