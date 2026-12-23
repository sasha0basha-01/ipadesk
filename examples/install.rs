//! Скачать версию и поставить на iPhone: cargo run --example install -- <app-id> <id-версии> <файл.ipa>
use ipadesk::tools;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, version, file] = args.as_slice() else { return Err("нужны app-id, id-версии и файл".into()) };
    let id = id.parse().map_err(|_| "app-id должен быть числом")?;
    let ipa = std::path::Path::new(file);
    let (udid, wireless) = tools::links()?.into_iter().next().ok_or("iPhone не виден")?;
    println!("iPhone по {}", if wireless { "Wi-Fi" } else { "кабелю" });
    if !ipa.is_file() {
        tools::download(id, Some(version), false, ipa, |_| {})?;
    }
    println!("скачано {} МБ", std::fs::metadata(ipa).map_err(|e| e.to_string())?.len() / 1_000_000);
    tools::install(&udid, ipa, |_| {})?;
    println!("установлено");
    Ok(())
}
