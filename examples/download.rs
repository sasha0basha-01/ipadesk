//! Живая проверка скачивания без установки: cargo run --example download -- <app-id> <папка>
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let id = args.next().and_then(|a| a.parse().ok()).ok_or("нужен ID приложения")?;
    let to = std::path::PathBuf::from(args.next().ok_or("нужна папка")?).join(format!("{id}.ipa"));
    let mut ticks = Vec::new();
    ipadesk::tools::download(id, None, false, &to, |b| ticks.push(b))?;
    let size = std::fs::metadata(&to).map_err(|e| e.to_string())?.len();
    println!("скачано {size} байт; ход загрузки: {:?}", ticks.iter().step_by(ticks.len() / 8 + 1).collect::<Vec<_>>());
    Ok(())
}
