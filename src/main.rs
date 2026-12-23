use eframe::egui;
use ipadesk::{app::App, catalog, tools};

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--check") {
        check();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([760.0, 480.0])
            // Пустая иконка: иначе eframe заменит в Dock AppIcon.icns на свою.
            .with_icon(egui::IconData::default()),
        ..Default::default()
    };
    eframe::run_native("IPA Desk", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// Проверка связи без окна: только чтение, ничего не ставит.
fn check() {
    fn show<T>(what: &str, r: Result<T, String>, f: impl Fn(&T) -> String) -> Option<T> {
        match r {
            Ok(v) => {
                println!("OK    {what}: {}", f(&v));
                Some(v)
            }
            Err(e) => {
                println!("ОШИБКА {what}: {e}");
                None
            }
        }
    }
    show("Apple ID", tools::account(), |_| "вход выполнен".into());
    let devices = show("iPhone", tools::devices(), |d| {
        d.iter().map(|d| format!("{} iOS {} по {}, Wi-Fi разрешён: {:?}", d.name, d.ios, if d.wireless { "Wi-Fi" } else { "кабелю" }, d.wifi_allowed)).collect::<Vec<_>>().join(", ")
    });
    for d in devices.unwrap_or_default() {
        show("Установлено", tools::installed(&d.udid), |a| a.len().to_string());
        show("Удалённые из App Store, которых нет в каталоге", tools::scan_phone(&d.udid, &catalog::builtin()), |a| {
            a.iter().map(|h| format!("{} ({})", h.name, h.id)).collect::<Vec<_>>().join(", ")
        });
    }
    let folders = ipadesk::backups::default_folders(&catalog::home());
    show("В копиях iPhone", tools::scan_backups(&folders, &catalog::builtin()), |f| {
        let apps = f.apps.iter().map(|h| format!("{} ({})", h.name, h.id)).collect::<Vec<_>>().join(", ");
        format!("копий {}, доступ закрыт: {}, удалённые: {apps}", f.copies, f.denied)
    });
    show("Доступно по покупкам", tools::purchases(), |a| a.len().to_string());
    for h in catalog::builtin() {
        show(&h.name, tools::version_ids(h.id), |v| format!("{} версий", v.len()));
    }
}
