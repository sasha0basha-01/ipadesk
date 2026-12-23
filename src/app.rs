//! Окно программы.

use crate::catalog;
use crate::model::*;
use crate::worker::{Event, Job, JobState, Source, Worker};
use eframe::egui::{self, Align, Button, Color32, Label, RichText, ScrollArea, TextEdit, Ui};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

const ROW: f32 = 30.0;
const DISK_ACCESS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
const GREEN: Color32 = Color32::from_rgb(40, 150, 80);
const RED: Color32 = Color32::from_rgb(205, 60, 50);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    OnPhone,
    Owned,
    Hidden,
    Search,
}

#[derive(Default)]
struct LoginForm {
    open: bool,
    email: String,
    password: String,
    code: String,
    busy: bool,
    /// Some(true): прошлый код не подошёл.
    need_code: Option<bool>,
    codes: Option<Sender<String>>,
    error: Option<String>,
}

struct JobRow {
    id: usize,
    name: String,
    udid: String,
    state: JobState,
}

struct VersionsWindow {
    app_id: u64,
    name: String,
    list: Option<Result<Vec<VersionInfo>, String>>,
    get_license: bool,
    keep: bool,
}

/// Данные, которые грузятся в фоне.
enum Load<T> {
    Idle,
    Busy,
    Ready(T),
    Failed(String),
}

impl<T: PartialEq> Load<T> {
    fn is(&self, r: &Result<T, String>) -> bool {
        match (self, r) {
            (Self::Ready(a), Ok(b)) => a == b,
            (Self::Failed(a), Err(b)) => a == b,
            _ => false,
        }
    }
}

impl<T> From<Result<T, String>> for Load<T> {
    fn from(r: Result<T, String>) -> Self {
        match r {
            Ok(v) => Self::Ready(v),
            Err(e) => Self::Failed(e),
        }
    }
}

struct Request {
    app_id: u64,
    name: String,
    external_id: Option<String>,
    get_license: bool,
    keep: bool,
}

pub struct App {
    worker: Worker,
    events: Receiver<Event>,
    tab: Tab,
    filter: String,
    status: StatusFilter,
    query: String,
    account: Load<Account>,
    login: LoginForm,
    devices: Load<Vec<Device>>,
    udid: Option<String>,
    installed: Load<Vec<InstalledApp>>,
    owned: Load<Vec<StoreApp>>,
    found: Load<Vec<StoreApp>>,
    custom: Vec<HiddenApp>,
    licenses: Rights,
    /// iPhone, которые уже проверены на удалённые приложения.
    scanned: HashSet<String>,
    /// Идёт поиск в резервных копиях iPhone.
    reading_backups: bool,
    /// macOS не дала прочитать папку с копиями.
    backups_denied: bool,
    new_id: String,
    new_name: String,
    versions: Option<VersionsWindow>,
    jobs: Vec<JobRow>,
    message: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = egui::vec2(8.0, 6.0);
            s.spacing.button_padding = egui::vec2(10.0, 4.0);
        });
        let (worker, events) = Worker::new(cc.egui_ctx.clone());
        worker.watch_devices();
        worker.account();
        let (custom, message) = match catalog::load(&catalog::default_path()) {
            Ok(c) => (c, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        worker.scan_backups(None, catalog::merged(&custom));
        Self {
            worker,
            events,
            tab: Tab::OnPhone,
            filter: String::new(),
            status: StatusFilter::All,
            query: String::new(),
            account: Load::Busy,
            login: LoginForm::default(),
            devices: Load::Busy,
            udid: None,
            installed: Load::Idle,
            owned: Load::Idle,
            found: Load::Idle,
            custom,
            licenses: Rights::new(),
            scanned: HashSet::new(),
            reading_backups: true,
            backups_denied: false,
            new_id: String::new(),
            new_name: String::new(),
            versions: None,
            jobs: Vec::new(),
            message,
        }
    }

    fn hidden(&self) -> Vec<HiddenApp> {
        catalog::merged(&self.custom)
    }

    /// Выбранный iPhone на кабеле, у которого доступ по Wi-Fi ещё выключен.
    fn wifi_off_device(&self) -> Option<String> {
        let Load::Ready(list) = &self.devices else { return None };
        list.iter()
            .find(|d| Some(&d.udid) == self.udid.as_ref())
            .filter(|d| !d.wireless && !d.name.is_empty() && d.wifi_allowed != Some(true))
            .map(|d| d.udid.clone())
    }

    fn refresh_phone(&mut self) {
        self.devices = Load::Busy;
        self.worker.devices();
    }

    /// Права проверяются по одному приложению, поэтому прошлые ответы Apple берём из файла.
    fn refresh_store(&mut self, recheck: bool) {
        let Load::Ready(account) = &self.account else { return };
        self.licenses =
            if recheck { Rights::new() } else { catalog::load_rights(&catalog::rights_path(), &account.email) };
        self.owned = Load::Busy;
        self.worker.purchases();
        let unknown = self.hidden().iter().map(|h| h.id).filter(|id| !self.licenses.contains_key(id)).collect();
        self.worker.licenses(unknown);
    }

    fn scan_backups(&mut self, folder: Option<PathBuf>) {
        if !self.reading_backups {
            self.reading_backups = true;
            self.worker.scan_backups(folder, self.hidden());
        }
    }

    /// Запоминает найденные приложения и возвращает число новых. Повторы
    /// отбрасываем: iPhone и копии могли проверяться одновременно.
    fn add_found(&mut self, found: &[HiddenApp]) -> usize {
        let new = new_delisted(found, &[], &self.hidden());
        if new.is_empty() {
            return 0;
        }
        let ids: Vec<u64> = new.iter().map(|h| h.id).collect();
        let count = ids.len();
        self.set_custom(self.custom.iter().cloned().chain(new).collect());
        if matches!(self.account, Load::Ready(_)) {
            self.worker.licenses(ids);
        }
        count
    }

    fn load_installed(&mut self) {
        match self.udid.clone() {
            Some(udid) => {
                self.installed = Load::Busy;
                self.worker.installed(udid);
            }
            None => self.installed = Load::Idle,
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Devices(r) if self.devices.is(&r) => {}
            Event::Devices(r) => {
                if let Ok(list) = &r {
                    let still_here = list.iter().any(|d| Some(&d.udid) == self.udid.as_ref());
                    if !still_here {
                        self.udid = list.first().map(|d| d.udid.clone());
                    }
                }
                self.devices = r.into();
                self.load_installed();
            }
            Event::Installed(udid, r) if Some(&udid) == self.udid.as_ref() => {
                if r.is_ok() && self.scanned.insert(udid.clone()) {
                    self.worker.scan_phone(udid, self.hidden());
                }
                self.installed = r.into();
            }
            Event::Installed(..) => {}
            Event::Scanned(_, Ok(found)) => drop(self.add_found(&found)),
            // Нет связи: повторим при следующем обновлении списка.
            Event::Scanned(udid, Err(_)) => drop(self.scanned.remove(&udid)),
            Event::Backups { by_hand, result } => {
                self.reading_backups = false;
                let text = match result {
                    Ok(r) => {
                        self.backups_denied = r.denied;
                        let new = self.add_found(&r.apps);
                        match (r.copies, new) {
                            (0, _) if r.denied => "macOS не дала прочитать эту папку.".into(),
                            (0, _) => "В этой папке нет копий iPhone.".into(),
                            (_, 0) => "Новых удалённых приложений в копии нет.".into(),
                            (_, n) => format!("Найдено новых удалённых приложений: {n}. Проверяю, какие из них ваши."),
                        }
                    }
                    Err(e) => format!("Поиск в копиях iPhone не удался: {e}"),
                };
                // Сам по себе поиск при запуске пользователя не отвлекает.
                if by_hand {
                    self.message = Some(text);
                }
            }
            Event::Account(r) => {
                let was_login = std::mem::take(&mut self.login.busy);
                self.login.need_code = None;
                self.login.codes = None;
                match r {
                    Ok(a) => {
                        self.login = LoginForm::default();
                        self.account = Load::Ready(a);
                        self.refresh_store(false);
                    }
                    Err(e) if was_login => self.login.error = Some(e),
                    Err(e) => self.account = Load::Failed(e),
                }
            }
            Event::LoggedOut(Ok(())) => {
                self.account = Load::Idle;
                self.owned = Load::Idle;
                self.licenses.clear();
            }
            Event::LoggedOut(Err(e)) => self.message = Some(e),
            Event::NeedCode(again) => self.login.need_code = Some(again),
            Event::Purchases(r) => self.owned = r.into(),
            Event::Search(r) => self.found = r.into(),
            Event::License(id, r) => {
                self.licenses.insert(id, r);
                if let Load::Ready(a) = &self.account {
                    if let Err(e) = catalog::save_rights(&catalog::rights_path(), &a.email, &self.licenses) {
                        self.message = Some(e);
                    }
                }
            }
            Event::Versions(id, r) => {
                if let Some(w) = self.versions.as_mut().filter(|w| w.app_id == id) {
                    w.list = Some(r);
                }
            }
            Event::WifiEnabled(Ok(())) => {
                self.message = Some(
                    "Wi-Fi включён. Отключите кабель: iPhone останется в списке, пока он разблокирован и в одной сети с Mac.".into(),
                );
                self.worker.devices();
            }
            Event::WifiEnabled(Err(e)) => self.message = Some(e),
            Event::Job(id, state) => {
                let done = state.finished();
                let Some(row) = self.jobs.iter_mut().find(|j| j.id == id) else { return };
                row.state = state;
                if done && Some(&row.udid) == self.udid.as_ref() {
                    self.load_installed();
                }
            }
        }
    }

    fn start(&mut self, name: String, source: Source) {
        let Some(udid) = self.udid.clone() else {
            self.message = Some("Подключите iPhone кабелем, разблокируйте и нажмите «Доверять».".into());
            return;
        };
        let id = self.jobs.len();
        self.jobs.push(JobRow { id, name: name.clone(), udid: udid.clone(), state: JobState::Queued });
        self.worker.enqueue(Job { id, name, udid, source });
    }

    fn install(&mut self, r: Request) {
        let source = Source::Store {
            app_id: r.app_id,
            external_id: r.external_id,
            get_license: r.get_license,
            keep: r.keep,
        };
        self.start(r.name, source);
    }

    /// Ставит в очередь, пропуская то, что уже в ней стоит.
    fn install_all(&mut self, requests: Vec<Request>) {
        for r in requests {
            let queued = self.jobs.iter().any(|j| j.name == r.name && !j.state.finished());
            if !queued {
                self.install(r);
            }
            if self.udid.is_none() {
                return;
            }
        }
    }

    fn open_versions(&mut self, app_id: u64, name: String, get_license: bool, keep: bool) {
        self.versions = Some(VersionsWindow { app_id, name, list: None, get_license, keep });
        self.worker.versions(app_id);
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("iPhone:");
            let mut changed = false;
            match &self.devices {
                Load::Idle | Load::Busy => drop(ui.spinner()),
                Load::Failed(e) => drop(ui.colored_label(RED, e)),
                Load::Ready(list) if list.is_empty() => {
                    ui.label("не подключён").on_hover_text(
                        "Первый раз подключите кабелем и нажмите «Включить Wi-Fi». Потом кабель не нужен: \
                         iPhone должен быть разблокирован и в одной сети Wi-Fi с Mac.",
                    );
                }
                Load::Ready(list) => {
                    let title = |d: &Device| {
                        let link = if d.wireless { "Wi-Fi" } else { "кабель" };
                        let name = if d.name.is_empty() { "iPhone заблокирован" } else { &d.name };
                        format!("{name} (iOS {}, {link})", d.ios)
                    };
                    let current = list.iter().find(|d| Some(&d.udid) == self.udid.as_ref());
                    egui::ComboBox::from_id_salt("device")
                        .selected_text(current.map(title).unwrap_or_default())
                        .show_ui(ui, |ui| {
                            for d in list {
                                changed |= ui
                                    .selectable_value(&mut self.udid, Some(d.udid.clone()), title(d))
                                    .changed();
                            }
                        });
                }
            }
            if changed {
                self.load_installed();
            }
            if let Some(udid) = self.wifi_off_device() {
                if ui.button("Включить Wi-Fi").clicked() {
                    self.worker.enable_wifi(udid);
                }
            }
            if ui.button("Обновить").clicked() {
                self.refresh_phone();
                if matches!(self.account, Load::Ready(_)) {
                    self.refresh_store(true);
                    self.scan_backups(None);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| match &self.account {
                Load::Busy => drop(ui.spinner()),
                Load::Ready(a) => {
                    let email = a.email.clone();
                    if ui.button("Выйти").clicked() {
                        self.account = Load::Busy;
                        self.worker.logout();
                    }
                    ui.label(email);
                    ui.strong("Apple ID:");
                }
                Load::Idle | Load::Failed(_) => {
                    if ui.button("Войти в Apple ID").clicked() {
                        self.login.open = true;
                    }
                }
            });
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (tab, title) in [
                (Tab::OnPhone, "На iPhone"),
                (Tab::Owned, "Все мои приложения"),
                (Tab::Hidden, "Удалённые из App Store"),
                (Tab::Search, "Поиск в App Store"),
            ] {
                ui.selectable_value(&mut self.tab, tab, title);
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Поставить из файла…").clicked() {
                    self.pick_file();
                }
            });
        });
    }

    fn pick_file(&mut self) {
        let picked: Option<PathBuf> = rfd::FileDialog::new().add_filter("IPA", &["ipa"]).pick_file();
        if let Some(path) = picked {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.start(name, Source::File(path));
        }
    }

    fn phone_tab(&mut self, ui: &mut Ui) {
        filter_box(ui, &mut self.filter);
        let filter = self.filter.to_lowercase();
        let Some(apps) = ready(ui, &self.installed, "Подключите iPhone") else { return };
        let owned: &[StoreApp] = if let Load::Ready(o) = &self.owned { o } else { &[] };
        let found: Vec<(&InstalledApp, Option<&StoreApp>)> = apps
            .iter()
            .filter(|a| matches_filter(&filter, &a.name, &a.bundle_id))
            .map(|a| {
                let update = owned.iter().find(|s| {
                    s.bundle_id == a.bundle_id
                        && install_status(s, std::slice::from_ref(a)) == InstallStatus::UpdateAvailable
                });
                (a, update)
            })
            .collect();
        let status_of = |update: &Option<&StoreApp>| match update {
            Some(_) => InstallStatus::UpdateAvailable,
            None => InstallStatus::UpToDate,
        };
        let statuses: Vec<InstallStatus> = found.iter().map(|(_, u)| status_of(u)).collect();
        let all_updates = status_bar(ui, &mut self.status, &statuses, false);
        let status = self.status;
        let mut clicked: Vec<Request> = Vec::new();
        if all_updates {
            clicked = found.iter().filter_map(|(_, u)| u.map(|s| request(s, false))).collect();
        }
        let rows: Vec<_> = found.iter().filter(|(_, u)| status.accepts(status_of(u))).collect();
        list(ui, rows.len(), |ui, i| {
            let (a, update) = rows[i];
            columns(ui, &a.name, &a.version, &a.bundle_id);
            if let Some(s) = update {
                if ui.button(format!("Обновить до {}", s.version)).clicked() {
                    clicked = vec![request(s, false)];
                }
            }
        });
        self.install_all(clicked);
    }

    fn store_tab(&mut self, ui: &mut Ui, search: bool) {
        if search {
            ui.horizontal(|ui| {
                let field = ui.add(TextEdit::singleline(&mut self.query).hint_text("Название приложения").desired_width(320.0));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Найти").clicked() || enter) && !self.query.trim().is_empty() {
                    self.found = Load::Busy;
                    self.worker.search(self.query.trim().to_owned());
                }
            });
        } else {
            filter_box(ui, &mut self.filter);
        }
        let filter = if search { String::new() } else { self.filter.to_lowercase() };
        let (source, hint) = if search { (&self.found, "Введите название") } else { (&self.owned, "Войдите в Apple ID") };
        let Some(apps) = ready(ui, source, hint) else { return };
        let installed: &[InstalledApp] = if let Load::Ready(i) = &self.installed { i } else { &[] };
        let owned: &[StoreApp] = if let Load::Ready(o) = &self.owned { o } else { &[] };
        let rows: Vec<&StoreApp> = apps.iter().filter(|a| matches_filter(&filter, &a.name, &a.bundle_id)).collect();
        // Apple не включает удалённые приложения в покупки, поэтому добавляем их сами.
        let hidden = if search { Vec::new() } else { self.hidden() };
        let delisted = delisted_in_purchases(&hidden, owned, &filter, &self.licenses);
        let on_phone = |h: &HiddenApp| !h.bundle_id.is_empty() && installed.iter().any(|a| a.bundle_id == h.bundle_id);
        let delisted_status = |h: &HiddenApp| if on_phone(h) { InstallStatus::UpToDate } else { InstallStatus::NotInstalled };
        let statuses: Vec<InstallStatus> = delisted
            .iter()
            .map(|h| delisted_status(h))
            .chain(rows.iter().map(|a| install_status(a, installed)))
            .collect();
        let nothing_found = statuses.is_empty();
        let all_updates = !search && !nothing_found && status_bar(ui, &mut self.status, &statuses, true);
        let updates: Vec<Request> = if all_updates {
            rows.iter()
                .filter(|a| install_status(a, installed) == InstallStatus::UpdateAvailable)
                .map(|a| request(a, false))
                .collect()
        } else {
            Vec::new()
        };
        let status = if search { StatusFilter::All } else { self.status };
        let delisted: Vec<&HiddenApp> = delisted.into_iter().filter(|h| status.accepts(delisted_status(h))).collect();
        let rows: Vec<&StoreApp> = rows.into_iter().filter(|a| status.accepts(install_status(a, installed))).collect();
        let total = delisted.len() + rows.len();
        ui.horizontal(|ui| {
            ui.label(format!("Приложений: {total}"));
            if !search {
                self.scan_progress(ui);
            }
        });
        if !search && nothing_found {
            self.not_found_hint(ui);
            return;
        }
        let (mut clicked, mut versions, mut old_versions) = (None, None, None);
        list(ui, total, |ui, i| {
            if let Some(h) = delisted.get(i) {
                if hidden_row(ui, h, installed, self.licenses.get(&h.id), true) {
                    old_versions = Some((h.id, h.name.clone()));
                }
                return;
            }
            let a = rows[i - delisted.len()];
            let is_owned = !search || owned.iter().any(|o| o.id == a.id);
            columns(ui, &a.name, &a.version, &a.bundle_id);
            if !is_owned && a.price > 0.0 {
                ui.weak("Платное: купите в App Store");
                return;
            }
            let title = match install_status(a, installed) {
                InstallStatus::NotInstalled if is_owned => "Установить",
                InstallStatus::NotInstalled => "Получить и установить",
                InstallStatus::UpdateAvailable => "Обновить",
                InstallStatus::UpToDate => {
                    ui.colored_label(GREEN, "Установлено");
                    ""
                }
            };
            if !title.is_empty() && ui.button(title).clicked() {
                clicked = Some(request(a, !is_owned));
            }
            if is_owned && ui.button("Версии…").clicked() {
                versions = Some((a.id, a.name.clone()));
            }
        });
        if let Some(r) = clicked {
            self.install(r);
        }
        self.install_all(updates);
        if let Some((id, name)) = versions {
            self.open_versions(id, name, false, false);
        }
        if let Some((id, name)) = old_versions {
            self.open_versions(id, name, false, true);
        }
    }

    fn scan_progress(&self, ui: &mut Ui) {
        let all = self.hidden();
        let checked = all.iter().filter(|h| self.licenses.contains_key(&h.id)).count();
        if checked < all.len() {
            ui.spinner();
            ui.weak(format!("Ищу удалённые из App Store: {}%", checked * 100 / all.len()));
        }
    }

    /// В покупках ничего не нашлось: предлагаем добавить приложение по ссылке.
    fn not_found_hint(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label("Этот Apple ID такого приложения не ставил, либо оно удалено из App Store и программа о нём ещё не знает.");
        ui.label("На iPhone: App Store → ваш профиль → «Покупки» → приложение → «Поделиться» → скопируйте ссылку и вставьте сюда:");
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.new_id).hint_text("ID или ссылка App Store").desired_width(420.0));
            if ui.button("Добавить").clicked() {
                // Ссылку могли вставить прямо в строку фильтра.
                let filter = self.filter.trim().to_owned();
                if parse_app_id(&filter).is_some() {
                    if self.new_id.trim().is_empty() {
                        self.new_id = filter;
                    }
                } else if name_from_link(&self.new_id).is_none() {
                    self.new_name = filter;
                }
                if self.add_hidden() {
                    self.filter.clear();
                }
            }
        });
    }

    fn hidden_tab(&mut self, ui: &mut Ui) {
        ui.label("Приложения, которые вы ставили с этого Apple ID, а потом их убрали из App Store.");
        ui.horizontal(|ui| {
            ui.label("Чего-то не хватает? Подключите старый iPhone, программа найдёт их на нём, или");
            if self.reading_backups {
                ui.spinner();
                ui.weak("ищу в копиях iPhone…");
            } else if ui.button("Выбрать папку с копией iPhone…").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                self.scan_backups(Some(folder));
            }
        });
        if self.backups_denied {
            ui.horizontal(|ui| {
                ui.label("Копии из Finder macOS закрывает от программ. Дайте IPA Desk «Доступ к диску» и откройте её заново:");
                if ui.button("Открыть настройки").clicked()
                    && let Err(e) = std::process::Command::new("open").arg(DISK_ACCESS).spawn()
                {
                    self.message = Some(e.to_string());
                }
            });
        }
        ui.label("Или вставьте ссылку на приложение:");
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.new_id).hint_text("ID или ссылка App Store").desired_width(280.0));
            ui.add(TextEdit::singleline(&mut self.new_name).hint_text("Название").desired_width(180.0));
            if ui.button("Добавить").clicked() {
                self.add_hidden();
            }
        });
        filter_box(ui, &mut self.filter);
        let filter = self.filter.to_lowercase();
        let all = visible_delisted(&self.hidden(), &self.custom, &self.licenses);
        let installed: &[InstalledApp] = if let Load::Ready(i) = &self.installed { i } else { &[] };
        let signed_in = matches!(self.account, Load::Ready(_));
        let (mut versions, mut remove) = (None, None);
        let builtin = catalog::builtin();
        if signed_in {
            ui.horizontal(|ui| {
                ui.label(format!("Приложений: {}", all.len()));
                self.scan_progress(ui);
            });
        }
        let apps: Vec<HiddenApp> =
            all.into_iter().filter(|h| matches_filter(&filter, &h.name, &h.bundle_id)).collect();
        list(ui, apps.len(), |ui, i| {
            let h = &apps[i];
            if hidden_row(ui, h, installed, self.licenses.get(&h.id), signed_in) {
                versions = Some((h.id, h.name.clone()));
            }
            if !builtin.iter().any(|b| b.id == h.id) && ui.button("Убрать").clicked() {
                remove = Some(h.id);
            }
        });
        if let Some((id, name)) = versions {
            self.open_versions(id, name, false, true);
        }
        if let Some(id) = remove {
            self.set_custom(self.custom.iter().filter(|h| h.id != id).cloned().collect());
        }
    }

    /// Возвращает true, если приложение добавлено.
    fn add_hidden(&mut self) -> bool {
        let Some(id) = parse_app_id(&self.new_id) else {
            self.message = Some("Нужен числовой ID или ссылка вида apps.apple.com/…/id123456789.".into());
            return false;
        };
        if self.hidden().iter().any(|h| h.id == id) {
            self.message = Some("Это приложение уже в списке.".into());
            return false;
        }
        let name = match self.new_name.trim() {
            "" => name_from_link(&self.new_id).unwrap_or_else(|| format!("Приложение {id}")),
            n => n.to_owned(),
        };
        let app = HiddenApp { id, name, bundle_id: String::new(), note: String::new() };
        self.set_custom(self.custom.iter().cloned().chain([app]).collect());
        self.new_id.clear();
        self.new_name.clear();
        if matches!(self.account, Load::Ready(_)) {
            self.worker.licenses(vec![id]);
        }
        true
    }

    fn set_custom(&mut self, apps: Vec<HiddenApp>) {
        match catalog::save(&catalog::default_path(), &apps) {
            Ok(()) => self.custom = apps,
            Err(e) => self.message = Some(e),
        }
    }

    fn jobs_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Установка");
            if self.jobs.iter().all(|j| j.state.finished()) && ui.small_button("Очистить").clicked() {
                self.jobs.clear();
            }
        });
        ScrollArea::vertical().max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
            for j in self.jobs.iter().rev() {
                ui.horizontal(|ui| {
                    cell(ui, 260.0, RichText::new(&j.name));
                    match &j.state {
                        JobState::Queued => drop(ui.weak("В очереди")),
                        JobState::Downloading(b) => {
                            ui.spinner();
                            ui.label(format!("Скачивание: {} МБ", b / 1_000_000));
                        }
                        JobState::Installing(p) => {
                            ui.add(egui::ProgressBar::new(*p).desired_width(260.0).text(format!("Установка {:.0}%", p * 100.0)));
                        }
                        JobState::Done => drop(ui.colored_label(GREEN, "Установлено")),
                        JobState::Failed(e) => drop(ui.colored_label(RED, e)),
                    }
                });
            }
        });
    }

    fn versions_window(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.versions else { return };
        let mut chosen = None;
        let modal = egui::Modal::new(egui::Id::unique("versions")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(&w.name);
            match &w.list {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Загружаю последние версии…");
                    });
                }
                Some(Err(e)) => drop(ui.colored_label(RED, e)),
                Some(Ok(list)) => {
                    for v in list {
                        ui.horizontal(|ui| {
                            cell(ui, 130.0, RichText::new(&v.version));
                            cell(ui, 110.0, RichText::new(&v.date));
                            if ui.button("Установить").clicked() {
                                chosen = Some(v.clone());
                            }
                        });
                    }
                }
            }
            if w.keep {
                ui.weak("IPA сохранится в Загрузки/iPhone-ipa.");
            }
            ui.button("Закрыть").clicked()
        });
        let close = modal.inner || modal.should_close();
        if let Some(v) = chosen {
            let r = Request {
                app_id: w.app_id,
                name: format!("{} {}", w.name, v.version),
                external_id: Some(v.external_id),
                get_license: w.get_license,
                keep: w.keep,
            };
            self.versions = None;
            self.install(r);
        } else if close {
            self.versions = None;
        }
    }

    fn login_window(&mut self, ctx: &egui::Context) {
        if !self.login.open {
            return;
        }
        let f = &mut self.login;
        let (mut submit, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("login")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading("Вход в Apple ID");
            ui.add_enabled_ui(!f.busy, |ui| {
                ui.add(TextEdit::singleline(&mut f.email).hint_text("Почта Apple ID").desired_width(f32::INFINITY));
                ui.add(TextEdit::singleline(&mut f.password).password(true).hint_text("Пароль").desired_width(f32::INFINITY));
            });
            if let Some(again) = f.need_code {
                ui.label(if again { "Код не подошёл, введите ещё раз:" } else { "Код с вашего устройства Apple:" });
                ui.add(TextEdit::singleline(&mut f.code).hint_text("6 цифр").desired_width(120.0));
            } else if f.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Связываюсь с Apple, первый вход может занять пару минут…");
                });
            }
            if let Some(e) = &f.error {
                ui.colored_label(RED, e);
            }
            ui.weak("Пароль получает только ipatool, программа его не сохраняет.");
            ui.horizontal(|ui| {
                let ready = if f.need_code.is_some() {
                    !f.code.trim().is_empty()
                } else {
                    !f.busy && !f.email.trim().is_empty() && !f.password.is_empty()
                };
                submit = ui.add_enabled(ready, Button::new("Продолжить")).clicked()
                    || (ready && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                cancel = ui.add_enabled(!f.busy || f.need_code.is_some(), Button::new("Отмена")).clicked();
            });
        });
        if cancel {
            // Закрытие канала кодов завершает ipatool.
            self.login = LoginForm::default();
        } else if submit && f.need_code.take().is_some() {
            let code = std::mem::take(&mut f.code).trim().to_owned();
            if f.codes.as_ref().is_none_or(|c| c.send(code).is_err()) {
                f.error = Some("Вход прерван, начните заново.".into());
                f.busy = false;
            }
        } else if submit {
            f.busy = true;
            f.error = None;
            f.codes = Some(self.worker.login(f.email.trim().to_owned(), std::mem::take(&mut f.password)));
        }
    }

    fn message_window(&mut self, ctx: &egui::Context) {
        let Some(text) = &self.message else { return };
        let modal = egui::Modal::new(egui::Id::unique("message")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(text);
            ui.button("Понятно").clicked()
        });
        if modal.inner || modal.should_close() {
            self.message = None;
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(e) = self.events.try_recv() {
            self.handle(e);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(6.0);
            self.top_bar(ui);
            self.tabs(ui);
            ui.add_space(4.0);
        });
        if !self.jobs.is_empty() {
            egui::Panel::bottom("jobs").show(ui, |ui| self.jobs_panel(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::OnPhone => self.phone_tab(ui),
            Tab::Owned => self.store_tab(ui, false),
            Tab::Hidden => self.hidden_tab(ui),
            Tab::Search => self.store_tab(ui, true),
        });
        let ctx = ui.ctx().clone();
        self.versions_window(&ctx);
        self.login_window(&ctx);
        self.message_window(&ctx);
    }
}

fn request(a: &StoreApp, get_license: bool) -> Request {
    Request { app_id: a.id, name: a.name.clone(), external_id: None, get_license, keep: false }
}

/// Строка удалённого приложения. Возвращает true, если нажато «Выбрать версию…».
fn hidden_row(
    ui: &mut Ui,
    h: &HiddenApp,
    installed: &[InstalledApp],
    license: Option<&Result<usize, String>>,
    signed_in: bool,
) -> bool {
    let on_phone = installed.iter().find(|a| !h.bundle_id.is_empty() && a.bundle_id == h.bundle_id);
    columns(ui, &h.name, on_phone.map_or("", |a| &a.version), &format!("ID {}  {}", h.id, h.note));
    let mut choose = false;
    match license {
        _ if !signed_in => drop(ui.weak("Войдите в Apple ID")),
        None => drop(ui.spinner()),
        Some(Err(e)) if e == NO_RIGHTS => {
            ui.colored_label(RED, "Этот Apple ID его не скачивал").on_hover_text(
                "Apple отдаёт удалённое приложение только тем Apple ID, которые скачивали его раньше. \
                 Войдите под тем Apple ID, с которым ставили это приложение.",
            );
        }
        Some(Err(e)) => drop(ui.colored_label(RED, "Недоступно").on_hover_text(e)),
        Some(Ok(_)) => {
            choose = ui.button("Выбрать версию…").clicked();
            if on_phone.is_some() {
                ui.colored_label(GREEN, "Установлено");
            }
        }
    }
    choose
}

/// Кнопки-фильтры с количеством. Возвращает true, если нажато «Обновить все».
fn status_bar(ui: &mut Ui, current: &mut StatusFilter, statuses: &[InstallStatus], with_missing: bool) -> bool {
    let mut buttons = vec![(StatusFilter::All, "Все"), (StatusFilter::Updates, "Можно обновить")];
    if with_missing {
        buttons.extend([(StatusFilter::Installed, "Установленные"), (StatusFilter::NotInstalled, "Не установленные")]);
    } else if matches!(current, StatusFilter::Installed | StatusFilter::NotInstalled) {
        // На вкладке iPhone всё установлено, этих кнопок там нет.
        *current = StatusFilter::All;
    }
    let count = |f: StatusFilter| statuses.iter().filter(|s| f.accepts(**s)).count();
    ui.horizontal(|ui| {
        for (filter, title) in buttons {
            ui.selectable_value(current, filter, format!("{title} ({})", count(filter)));
        }
        let updates = count(StatusFilter::Updates);
        *current == StatusFilter::Updates && updates > 0 && ui.button(format!("Обновить все ({updates})")).clicked()
    })
    .inner
}

fn filter_box(ui: &mut Ui, filter: &mut String) {
    ui.add(TextEdit::singleline(filter).hint_text("Фильтр по названию").desired_width(320.0));
}

fn ready<'a, T>(ui: &mut Ui, data: &'a Load<T>, idle: &str) -> Option<&'a T> {
    match data {
        Load::Ready(v) => return Some(v),
        Load::Idle => drop(ui.weak(idle)),
        Load::Busy => drop(ui.spinner()),
        Load::Failed(e) => drop(ui.colored_label(RED, e)),
    }
    None
}

fn list(ui: &mut Ui, rows: usize, mut row: impl FnMut(&mut Ui, usize)) {
    ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, rows, |ui, range| {
        for i in range {
            ui.horizontal(|ui| {
                ui.set_height(ROW);
                row(ui, i);
            });
        }
    });
}

fn columns(ui: &mut Ui, name: &str, version: &str, detail: &str) {
    cell(ui, 260.0, RichText::new(name).strong());
    cell(ui, 90.0, RichText::new(version));
    cell(ui, 270.0, RichText::new(detail).weak());
}

fn cell(ui: &mut Ui, width: f32, text: RichText) {
    ui.allocate_ui_with_layout(egui::vec2(width, 20.0), egui::Layout::left_to_right(Align::Center), |ui| {
        ui.set_width(width);
        ui.add(Label::new(text).truncate());
    });
}
