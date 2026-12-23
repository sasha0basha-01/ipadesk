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
