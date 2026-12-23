//! Фоновые операции: окно не ждёт сеть и телефон, установки идут по очереди.

use crate::model::*;
use crate::{backups, catalog, login, process, tools, wifi};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const VERSIONS_SHOWN: usize = 12;
const PARALLEL: usize = 4;
const CHECKS: usize = 3;
const POLL: Duration = Duration::from_secs(5);

pub enum Event {
    Devices(Result<Vec<Device>, String>),
    Installed(String, Result<Vec<InstalledApp>, String>),
    /// Удалённые из App Store приложения, найденные на iPhone.
    Scanned(String, Result<Vec<HiddenApp>, String>),
    /// Удалённые из App Store приложения из резервных копий на этом Mac.
    Backups { by_hand: bool, result: Result<backups::Found, String> },
    Account(Result<Account, String>),
    LoggedOut(Result<(), String>),
    NeedCode(bool),
    Purchases(Result<Vec<StoreApp>, String>),
    Search(Result<Vec<StoreApp>, String>),
    /// Число доступных версий либо причина отказа.
    License(u64, Result<usize, String>),
    Versions(u64, Result<Vec<VersionInfo>, String>),
    WifiEnabled(Result<(), String>),
    Job(usize, JobState),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobState {
    Queued,
    Downloading(u64),
    Installing(f32),
    Done,
    Failed(String),
}

impl JobState {
    pub fn finished(&self) -> bool {
        matches!(self, Self::Done | Self::Failed(_))
    }
}

pub enum Source {
    Store { app_id: u64, external_id: Option<String>, get_license: bool, keep: bool },
    File(PathBuf),
}

pub struct Job {
    pub id: usize,
    pub name: String,
    pub udid: String,
    pub source: Source,
}

#[derive(Clone)]
struct Reporter {
    tx: Sender<Event>,
    ctx: egui::Context,
}

impl Reporter {
    fn send(&self, e: Event) {
        // Ошибка возможна только при закрытии окна.
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }
}

pub struct Worker {
    out: Reporter,
    queue: Sender<Job>,
}

impl Worker {
    pub fn new(ctx: egui::Context) -> (Self, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let (queue, jobs) = mpsc::channel::<Job>();
        let out = Reporter { tx, ctx };
        let reporter = out.clone();
        std::thread::spawn(move || {
            for job in jobs {
                let id = job.id;
                let state = match run_job(job, &|s| reporter.send(Event::Job(id, s))) {
                    Ok(()) => JobState::Done,
                    Err(e) => JobState::Failed(e),
                };
                reporter.send(Event::Job(id, state));
            }
        });
        (Self { out, queue }, rx)
    }

    fn spawn(&self, f: impl FnOnce() -> Event + Send + 'static) {
        let out = self.out.clone();
        std::thread::spawn(move || out.send(f()));
    }

    pub fn devices(&self) {
        self.spawn(|| Event::Devices(tools::devices()));
    }
    /// Следит за подключением: iPhone появляется в окне сам, по кабелю и по Wi-Fi.
    pub fn watch_devices(&self) {
        let out = self.out.clone();
        std::thread::spawn(move || {
            let mut last = None;
            loop {
                let now = tools::links();
                if last.as_ref() != Some(&now) {
                    let devices = tools::devices();
                    // Без имени iPhone ещё заблокирован или спит: проверить снова.
                    let ready = devices.as_ref().map_or(true, |d| d.iter().all(|d| !d.name.is_empty()));
                    last = ready.then_some(now);
                    out.send(Event::Devices(devices));
                }
                std::thread::sleep(POLL);
            }
        });
    }
    pub fn enable_wifi(&self, udid: String) {
        self.spawn(move || Event::WifiEnabled(wifi::enable(&udid)));
    }
    pub fn installed(&self, udid: String) {
        self.spawn(move || {
            let r = tools::installed(&udid);
            Event::Installed(udid, r)
        });
    }
    pub fn scan_phone(&self, udid: String, known: Vec<HiddenApp>) {
        self.spawn(move || {
            let r = tools::scan_phone(&udid, &known);
            Event::Scanned(udid, r)
        });
    }
    /// `folder` задан, если пользователь сам выбрал папку с копией.
    pub fn scan_backups(&self, folder: Option<PathBuf>, known: Vec<HiddenApp>) {
        self.spawn(move || {
            let by_hand = folder.is_some();
            let folders = folder.map_or_else(|| backups::default_folders(&catalog::home()), |f| vec![f]);
            Event::Backups { by_hand, result: tools::scan_backups(&folders, &known) }
        });
    }
    pub fn account(&self) {
        self.spawn(|| Event::Account(tools::account()));
    }
    pub fn logout(&self) {
        self.spawn(|| Event::LoggedOut(tools::logout()));
    }
    pub fn purchases(&self) {
        self.spawn(|| Event::Purchases(tools::purchases()));
    }
    pub fn search(&self, term: String) {
        self.spawn(move || Event::Search(tools::search(&term)));
    }
    /// Проверяет права по очереди в несколько потоков, чтобы не слать Apple всю пачку сразу.
    pub fn licenses(&self, ids: Vec<u64>) {
        let queue = Arc::new(Mutex::new(ids.into_iter()));
        for _ in 0..CHECKS {
            let (out, queue) = (self.out.clone(), queue.clone());
            std::thread::spawn(move || {
                loop {
                    let next = queue.lock().map(|mut q| q.next());
                    let Ok(Some(id)) = next else { break };
                    out.send(Event::License(id, tools::version_ids(id).map(|v| v.len())));
                }
            });
        }
    }
    pub fn versions(&self, app_id: u64) {
        self.spawn(move || Event::Versions(app_id, latest_versions(app_id)));
    }
    pub fn login(&self, email: String, password: String) -> Sender<String> {
        let (codes, code_rx) = mpsc::channel();
        let out = self.out.clone();
        self.spawn(move || {
            let r = process::find_tool("ipatool").and_then(|tool| {
                login::login(&tool, &email, password, &code_rx, |again| out.send(Event::NeedCode(again)))
            });
            Event::Account(r)
        });
        codes
    }
    pub fn enqueue(&self, job: Job) {
        self.out.send(Event::Job(job.id, JobState::Queued));
        // Очередь живёт столько же, сколько окно.
        let _ = self.queue.send(job);
    }
}

/// Сведения о последних версиях, по несколько запросов одновременно.
pub fn latest_versions(app_id: u64) -> Result<Vec<VersionInfo>, String> {
    let ids: Vec<String> = tools::version_ids(app_id)?.into_iter().take(VERSIONS_SHOWN).collect();
    let mut found = Vec::with_capacity(ids.len());
    for group in ids.chunks(PARALLEL) {
        let results: Vec<_> = std::thread::scope(|s| {
            let running: Vec<_> =
                group.iter().map(|v| s.spawn(move || tools::version_info(app_id, v))).collect();
            running
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err("сбой при чтении версии".into())))
                .collect()
        });
        for r in results {
            found.push(r?);
        }
    }
    Ok(found)
}

fn run_job(job: Job, report: &dyn Fn(JobState)) -> Result<(), String> {
    let install = |ipa: &Path| {
        report(JobState::Installing(0.0));
        tools::install(&job.udid, ipa, |p| report(JobState::Installing(p)))
    };
    let (app_id, external_id, get_license, keep) = match &job.source {
        Source::File(path) => {
            tools::verify_ipa(path)?;
            return install(path);
        }
        Source::Store { app_id, external_id, get_license, keep } => {
            (*app_id, external_id.as_deref(), *get_license, *keep)
        }
    };
    let dir = catalog::home().join("Library/Caches/ipadesk");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Нет папки для загрузки: {e}"))?;
    let ipa = dir.join(format!("{app_id}-{}.ipa", external_id.unwrap_or("latest")));
    let result = tools::retry_damaged(|| {
        report(JobState::Downloading(0));
        tools::download(app_id, external_id, get_license, &ipa, |b| report(JobState::Downloading(b)))?;
        install(&ipa)
    });
    if !ipa.is_file() {
        return result;
    }
    if keep {
        // Файл сохраняется и при неудачной установке: удалённое приложение могут закрыть.
        let saved = keep_ipa(&ipa, &job.name, external_id);
        return result.and(saved);
    }
    let _ = std::fs::remove_file(&ipa);
    result
}

fn keep_ipa(ipa: &Path, name: &str, external_id: Option<&str>) -> Result<(), String> {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    let dir = catalog::home().join("Downloads/iPhone-ipa");
    let to = dir.join(format!("{safe}-{}.ipa", external_id.unwrap_or("latest")));
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::rename(ipa, &to))
        .map_err(|e| format!("Установлено, но IPA не сохранён: {e}"))
}
