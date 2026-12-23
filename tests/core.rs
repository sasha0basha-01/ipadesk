use ipadesk::{catalog, login, model::*, tools};
use std::cmp::Ordering;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc;

fn app(bundle: &str, version: &str) -> StoreApp {
    StoreApp { id: 1, bundle_id: bundle.into(), name: "A".into(), version: version.into(), price: 0.0 }
}

#[test]
fn versions_compare_numerically() {
    assert_eq!(compare_versions("6.9", "6.13.5"), Ordering::Less);
    assert_eq!(compare_versions("7.0", "7"), Ordering::Equal);
    assert_eq!(compare_versions("12.15.0", "12.9.9"), Ordering::Greater);
}

#[test]
fn status_reflects_installed_version() {
    let on_phone = [InstalledApp { bundle_id: "x".into(), name: "X".into(), version: "1.2".into() }];
    assert_eq!(install_status(&app("y", "1"), &on_phone), InstallStatus::NotInstalled);
    assert_eq!(install_status(&app("x", "1.10"), &on_phone), InstallStatus::UpdateAvailable);
    assert_eq!(install_status(&app("x", "1.2"), &on_phone), InstallStatus::UpToDate);
}

#[test]
fn ipatool_json_and_errors() {
    let ok = r#"{"level":"info","apps":[{"id":7,"bundleID":"a.b","name":"N","version":"1","price":0}],"totalCount":344}"#;
    let page = parse_store_apps(&parse_ipatool(ok).unwrap()).unwrap();
    assert_eq!((page.total, page.apps[0].bundle_id.as_str()), (344, "a.b"));
    let e = parse_ipatool(r#"{"level":"error","error":"license is required","success":false}"#).unwrap_err();
    assert!(e.contains("нет прав"));
    assert!(parse_ipatool("panic").is_err());
}

#[test]
fn version_ids_newest_first() {
    let v = serde_json::json!({"externalVersionIdentifiers": ["99", "100", "7"]});
    assert_eq!(parse_version_ids(&v), ["100", "99", "7"]);
}

#[test]
fn percent_and_app_id() {
    assert_eq!(parse_percent("Install: CopyingFile (40%)"), Some(0.4));
    assert_eq!(parse_percent("Install: Complete"), None);
    assert_eq!(parse_app_id(" 492224193 "), Some(492224193));
    assert_eq!(parse_app_id("https://apps.apple.com/ru/app/x/id6769745089?l=ru"), Some(6769745089));
    assert_eq!(parse_app_id("сбер"), None);
}

#[test]
fn installed_list_from_plist() {
    let xml = br#"<?xml version="1.0"?><plist version="1.0"><array>
      <dict><key>CFBundleIdentifier</key><string>b.b</string><key>CFBundleDisplayName</key><string>Beta</string><key>CFBundleShortVersionString</key><string>2</string></dict>
      <dict><key>CFBundleIdentifier</key><string>a.a</string></dict></array></plist>"#;
    let apps = parse_installed(xml).unwrap();
    assert_eq!(apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["a.a", "Beta"]);
}

#[test]
fn catalog_round_trip_and_corruption() {
    let p = std::env::temp_dir().join(format!("ipadesk-{}/c.json", std::process::id()));
    assert!(catalog::load(&p).unwrap().is_empty());
    catalog::save(&p, &catalog::builtin()).unwrap();
    assert_eq!(catalog::load(&p).unwrap(), catalog::builtin());
    std::fs::write(&p, "{").unwrap();
    assert!(catalog::load(&p).is_err());
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
}

/// Поддельный ipatool с теми же запросами, что в cmd/auth.go 2.8.3.
fn fake_login(name: &str, password: &str, codes: &[&str]) -> (Result<Account, String>, Vec<bool>) {
    let p = std::env::temp_dir().join(format!("ipadesk-fake-{name}-{}", std::process::id()));
    std::fs::write(&p, r#"#!/bin/bash
case "$*" in *right*) exit 9;; esac
printf 'enter password: '; read -rs pw; echo
[ "$pw" = right ] || { echo '{"level":"error","error":"invalid credentials"}'; exit 1; }
printf 'enter 2FA code: '
while read -r c; do [ "$c" = 123456 ] && break; printf 'invalid 2FA code, please try again: '; done
echo '{"level":"info","name":"Имя","email":"a@b.c","success":true}'
"#).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (tx, rx) = mpsc::channel();
    codes.iter().for_each(|c| tx.send((*c).to_owned()).unwrap());
    let mut asked = Vec::new();
    let r = login::login(&p, "a@b.c", password.to_owned(), &rx, |again| asked.push(again));
    std::fs::remove_file(&p).unwrap();
    (r, asked)
}

#[test]
fn login_with_code_retry() {
    let (r, asked) = fake_login("ok", "right", &["000000", "123456"]);
    assert_eq!(r.unwrap(), Account { email: "a@b.c".into(), name: "Имя".into() });
    assert_eq!(asked, [false, true]);
}

#[test]
fn login_wrong_password() {
    let (r, asked) = fake_login("bad", "nope", &[]);
    assert!(r.unwrap_err().contains("Неверный"));
    assert!(asked.is_empty());
}

#[test]
fn damaged_package_is_detected() {
    let dir = std::env::temp_dir().join(format!("ipadesk-zip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, zip) = (dir.join("a.txt"), dir.join("a.ipa"));
    std::fs::write(&src, "0123456789".repeat(5000)).unwrap();
    let ok = std::process::Command::new("zip").args(["-0", "-jq"]).args([&zip, &src]).status().unwrap();
    assert!(ok.success());
    assert_eq!(tools::verify_ipa(&zip), Ok(()));
    let mut bytes = std::fs::read(&zip).unwrap();
    bytes[20000] ^= 0xff;
    std::fs::write(&zip, bytes).unwrap();
    assert!(tools::verify_ipa(&zip).unwrap_err().contains(tools::DAMAGED));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn only_damaged_package_is_retried_once() {
    let attempts = |error: &str| {
        let mut n = 0;
        let r = tools::retry_damaged(|| { n += 1; Err(explain_error(error)) });
        assert!(r.is_err());
        n
    };
    assert_eq!(attempts("ERROR: Install failed. Got error \"PackageExtractionFailed\""), 2);
    assert_eq!(attempts("license is required"), 1);
}

#[test]
fn unknown_error_shows_only_error_line() {
    assert_eq!(explain_error("Copying... DONE.\nERROR: Something odd\n"), "ERROR: Something odd");
}

#[test]
fn cable_is_preferred_over_wifi() {
    let links = merge_links("A\n", "A\nB\n\n");
    assert_eq!(links, [("A".to_owned(), false), ("B".to_owned(), true)]);
    assert!(merge_links("", "\n").is_empty());
}

#[test]
fn enabling_wifi_without_cable_explains_itself() {
    let e = ipadesk::wifi::enable("00000000-0000000000000000").unwrap_err();
    assert!(e.contains("кабелем"), "{e}");
}

#[test]
fn keychain_clash_is_retried() {
    let mut n = 0;
    let r = tools::retry_keychain(|| {
        n += 1;
        if n < 3 { Err("The specified item already exists in the keychain. (-25299)".to_owned()) } else { Ok(n) }
    });
    assert_eq!(r, Ok(3));
    let mut m = 0;
    let _: Result<(), _> = tools::retry_keychain(|| { m += 1; Err("license is required".to_owned()) });
    assert_eq!(m, 1);
}

#[test]
fn name_is_taken_from_store_link() {
    let link = "https://apps.apple.com/ru/app/%D0%B1%D0%B8%D0%B7%D0%BD%D0%B5%D1%81-%D0%BF%D1%83%D0%BB%D1%8C%D1%81/id123456789?l=ru";
    assert_eq!(name_from_link(link).as_deref(), Some("Бизнес пульс"));
    assert_eq!(name_from_link("https://apps.apple.com/us/app/s7-airlines/id123456789").as_deref(), Some("S7 airlines"));
    assert_eq!(name_from_link("https://apps.apple.com/app/id123456789"), None);
    assert_eq!(name_from_link("https://apps.apple.com/us/app/-/id123456789"), None);
    assert_eq!(name_from_link("https://apps.apple.com/us/app/100%/id123456789").as_deref(), Some("100%"));
    assert_eq!(name_from_link("123456789"), None);
}

#[test]
fn only_apps_of_this_apple_id_are_listed() {
    let hidden = catalog::merged(&[]);
    let rights = Rights::from([
        (353127685, Ok(257)),
        (455652438, Ok(236)),
        (564177498, Ok(520)),
        (472951966, Err(NO_RIGHTS.to_owned())),
    ]);
    let ids = |filter: &str, owned: &[StoreApp]| -> Vec<u64> {
        delisted_in_purchases(&hidden, owned, filter, &rights).iter().map(|h| h.id).collect()
    };
    // Справочник сам по себе не показывается: ни «нет прав», ни «ещё не проверено».
    assert_eq!(ids("", &[]), [455652438, 353127685, 564177498]);
    assert!(ids("втб", &[]).is_empty());
    assert!(ids("сбер", &[]).is_empty());
    assert_eq!(ids("т-банк", &[]), [455652438]);
    assert_eq!(ids("вконтакте", &[]), [564177498]);
    // Уже есть в истории покупок: второй раз не показывать.
    let bought = StoreApp { id: 564177498, ..app("com.vk.vkclient", "8") };
    assert!(ids("вконтакте", &[bought]).is_empty());
}

#[test]
fn delisted_tab_keeps_only_own_apps_and_manual_additions() {
    let app = |id, note: &str| HiddenApp { id, name: id.to_string(), bundle_id: String::new(), note: note.into() };
    let by_hand = app(900000001, "");
    let from_phone = app(900000002, FOUND_ON_PHONE);
    let custom = [by_hand, from_phone];
    let mut rights = Rights::from([(492224193, Ok(242)), (900000001, Err(NO_RIGHTS.into())), (900000002, Err(NO_RIGHTS.into()))]);
    let ids = |rights: &Rights| -> Vec<u64> { visible_delisted(&catalog::merged(&custom), &custom, rights).iter().map(|h| h.id).collect() };
    // Добавленное вручную видно и без прав, иначе непонятно, куда оно делось.
    assert_eq!(ids(&rights), [492224193, 900000001]);
    rights.insert(900000002, Ok(3));
    assert_eq!(ids(&rights), [492224193, 900000002, 900000001]);
}

#[test]
fn builtin_catalog_has_no_duplicates_and_wins_over_custom() {
    let own = HiddenApp { id: 564177498, name: "Мой VK".into(), bundle_id: String::new(), note: String::new() };
    let extra = HiddenApp { id: 111222333, name: "Своё".into(), bundle_id: String::new(), note: String::new() };
    let all = catalog::merged(&[own, extra]);
    let mut ids: Vec<u64> = all.iter().map(|h| h.id).collect();
    assert_eq!(all.len(), catalog::builtin().len() + 1);
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all.len());
    for id in [564177498, 511310430, 696551382] {
        assert!(ids.contains(&id));
    }
}

#[test]
fn store_ids_are_read_from_phone_metadata() {
    let meta = |id: u64| {
        let mut d = plist::Dictionary::new();
        d.insert("itemId".into(), plist::Value::Integer(id.into()));
        let mut raw = Vec::new();
        plist::Value::Dictionary(d).to_writer_binary(&mut raw).unwrap();
        plist::Value::Data(raw)
    };
    let row = |name: &str, bundle: &str, metadata: Option<plist::Value>| {
        let mut d = plist::Dictionary::new();
        d.insert("CFBundleDisplayName".into(), name.into());
        d.insert("CFBundleIdentifier".into(), bundle.into());
        if let Some(m) = metadata {
            d.insert("iTunesMetadata".into(), m);
        }
        plist::Value::Dictionary(d)
    };
    let list = plist::Value::Array(vec![
        row("S7", "ru.s7", Some(meta(111222333))),
        row("Из Xcode", "dev.app", None),
        row("Битое", "bad.app", Some(plist::Value::Data(b"junk".to_vec()))),
    ]);
    let mut xml = Vec::new();
    list.to_writer_xml(&mut xml).unwrap();
    let apps = parse_phone_store_ids(&xml).unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!((apps[0].id, apps[0].name.as_str(), apps[0].bundle_id.as_str()), (111222333, "S7", "ru.s7"));
}

#[test]
fn live_apps_are_not_reported_as_delisted() {
    let app = |id| HiddenApp { id, name: id.to_string(), bundle_id: String::new(), note: String::new() };
    let found = vec![app(1), app(2), app(3)];
    let page = r#"{"resultCount":1,"results":[{"trackId":2,"trackName":"x"}]}"#;
    let live = parse_lookup(page).unwrap();
    assert_eq!(live, [2]);
    let left: Vec<u64> = new_delisted(&found, &live, &[app(3)]).iter().map(|h| h.id).collect();
    assert_eq!(left, [1]);
    // Сбой магазина не должен превратить все приложения в «удалённые».
    assert!(parse_lookup("<html>503</html>").is_err());
}

#[test]
fn rights_are_remembered_per_apple_id() {
    let p = std::env::temp_dir().join(format!("ipadesk-rights-{}/r.json", std::process::id()));
    let mut rights = Rights::new();
    rights.insert(1, Ok(5));
    rights.insert(2, Err(NO_RIGHTS.into()));
    rights.insert(3, Err("нет сети".into()));
    catalog::save_rights(&p, "a@x.ru", &rights).unwrap();
    catalog::save_rights(&p, "b@x.ru", &Rights::new()).unwrap();
    let back = catalog::load_rights(&p, "a@x.ru");
    assert_eq!(back.get(&1), Some(&Ok(5)));
    assert_eq!(back.get(&2), Some(&Err(NO_RIGHTS.to_owned())));
    // Временный сбой не запоминаем: проверим в следующий раз.
    assert!(!back.contains_key(&3));
    assert!(catalog::load_rights(&p, "b@x.ru").is_empty());
    std::fs::write(&p, "{").unwrap();
    assert!(catalog::load_rights(&p, "a@x.ru").is_empty());
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
}

#[test]
fn status_filter_selects_apps() {
    use InstallStatus::*;
    let shown = |f: StatusFilter| [NotInstalled, UpToDate, UpdateAvailable].map(|s| f.accepts(s));
    assert_eq!(shown(StatusFilter::All), [true, true, true]);
    assert_eq!(shown(StatusFilter::Updates), [false, false, true]);
    // Приложение с доступным обновлением тоже установлено.
    assert_eq!(shown(StatusFilter::Installed), [false, true, true]);
    assert_eq!(shown(StatusFilter::NotInstalled), [true, false, false]);
}

#[test]
fn bundled_tools_are_looked_up_only_inside_the_app() {
    use ipadesk::process::bundled;
    use std::path::{Path, PathBuf};
    let app = Path::new("/Applications/IPA Desk.app/Contents/MacOS/ipadesk");
    assert_eq!(bundled(app, "bin"), Some(PathBuf::from("/Applications/IPA Desk.app/Contents/Helpers/bin")));
    assert_eq!(bundled(Path::new("/code/target/release/ipadesk"), "bin"), None);
}

/// Описание копии iPhone, как его пишут Finder и iMazing.
fn backup_info(apps: &[(&str, u64, &str)]) -> Vec<u8> {
    let mut list = plist::Dictionary::new();
    for (bundle, id, name) in apps {
        let mut meta = plist::Dictionary::new();
        meta.insert("itemId".into(), plist::Value::Integer((*id).into()));
        meta.insert("itemName".into(), (*name).into());
        let mut raw = Vec::new();
        plist::Value::Dictionary(meta).to_writer_binary(&mut raw).unwrap();
        let mut app = plist::Dictionary::new();
        app.insert("iTunesMetadata".into(), plist::Value::Data(raw));
        list.insert((*bundle).into(), plist::Value::Dictionary(app));
    }
    // Приложение, поставленное не из App Store.
    list.insert("dev.app".into(), plist::Value::Dictionary(plist::Dictionary::new()));
    let mut info = plist::Dictionary::new();
    info.insert("Applications".into(), plist::Value::Dictionary(list));
    let mut raw = Vec::new();
    plist::Value::Dictionary(info).to_writer_xml(&mut raw).unwrap();
    raw
}

#[test]
fn apps_are_found_in_iphone_backups() {
    use ipadesk::backups;
    let root = std::env::temp_dir().join(format!("ipadesk-backups-{}", std::process::id()));
    let folders = backups::default_folders(&root);
    let put = |path: std::path::PathBuf, raw: &[u8]| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, raw).unwrap();
    };
    put(folders[0].join("PHONE/Info.plist"), &backup_info(&[("ru.s7", 11, "S7"), ("ru.a", 12, "A")]));
    // Внутрь самой копии не заходим.
    put(folders[0].join("PHONE/ab/Info.plist"), &backup_info(&[("inside", 99, "Нет")]));
    put(folders[1].join("OLD/Info.plist.tmp"), &backup_info(&[("ru.s7", 11, "S7"), ("ru.b", 13, "Б")]));
    put(folders[1].join("iMazing.Versions/Versions/OLD/2026/Info.plist"), &backup_info(&[("ru.c", 14, "В")]));
    put(folders[1].join("BROKEN/Info.plist"), b"junk");

    let found = backups::read(&folders);
    let mut ids: Vec<u64> = found.apps.iter().map(|a| a.id).collect();
    ids.sort();
    assert_eq!((ids, found.copies, found.denied), (vec![11, 12, 13, 14], 3, false));
    let s7 = found.apps.iter().find(|a| a.id == 11).unwrap();
    assert_eq!((s7.name.as_str(), s7.bundle_id.as_str(), s7.note.as_str()), ("S7", "ru.s7", FOUND_IN_BACKUP));
    // Пользователь может указать и саму копию, и папку, которой нет.
    assert_eq!(backups::read(&[folders[0].join("PHONE")]).copies, 1);
    let missing = backups::read(&[root.join("нет")]);
    assert!(missing.copies == 0 && !missing.denied);

    let closed = folders[0].join("PHONE");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let denied = backups::read(&folders[..1]);
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(denied.denied && denied.apps.is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn backup_apps_of_another_apple_id_stay_hidden() {
    let app = |id, note: &str| HiddenApp { id, name: id.to_string(), bundle_id: String::new(), note: note.into() };
    let custom = [app(1, FOUND_IN_BACKUP), app(2, FOUND_IN_BACKUP), app(3, "")];
    let mut rights = Rights::new();
    rights.insert(1, Ok(5));
    rights.insert(2, Err(NO_RIGHTS.into()));
    let ids: Vec<u64> = visible_delisted(&custom, &custom, &rights).iter().map(|h| h.id).collect();
    assert_eq!(ids, [1, 3]);
}
