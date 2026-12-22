//! Живая проверка списка версий: cargo run --example versions -- <app-id>
fn main() -> Result<(), String> {
    let id = std::env::args().nth(1).and_then(|a| a.parse().ok()).ok_or("нужен ID приложения")?;
    for v in ipadesk::worker::latest_versions(id)? {
        println!("{} {} {}", v.version, v.date, v.external_id);
    }
    Ok(())
}
