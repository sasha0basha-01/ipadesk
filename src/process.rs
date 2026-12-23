//! Запуск внешних программ с потоковым чтением вывода и предельным временем.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Once;
use std::time::{Duration, Instant};

const FIRST_RUN_LIMIT: Duration = Duration::from_secs(120);

pub struct Output {
    pub ok: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl Output {
    pub fn text(&self) -> String {
        format!("{}\n{}", String::from_utf8_lossy(&self.stdout), self.stderr)
    }
}

/// Папка с утилитами внутри IPA Desk.app: `Contents/Helpers/{bin,lib}`.
pub fn bundled(exe: &Path, sub: &str) -> Option<PathBuf> {
    let contents = exe.parent()?.parent()?;
    contents.ends_with("Contents").then(|| contents.join("Helpers").join(sub))
}

/// То же для запущенной программы; при запуске через cargo вложенных утилит нет.
pub fn bundled_here(sub: &str) -> Option<PathBuf> {
    bundled(&std::env::current_exe().ok()?, sub)
}

/// Сначала вложенные утилиты, потом Homebrew. Из Finder PATH пустой,
/// поэтому пути Homebrew проверяются явно.
pub fn find_tool(name: &str) -> Result<PathBuf, String> {
    let from_path = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    bundled_here("bin")
        .into_iter()
        .chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from))
        .chain(from_path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("Не найдена программа {name}. Установите: brew install ipatool ideviceinstaller"))
}

/// Первый запуск каждой новой утилиты macOS задерживает на свою проверку,
/// иногда на десятки секунд. Без ожидания короткие команды к iPhone
/// обрывались бы по времени сразу после установки IPA Desk.
fn wait_for_first_run_check() {
    static DONE: Once = Once::new();
    DONE.call_once(|| {
        let Some(dir) = bundled_here("bin") else { return };
        let started = Instant::now();
        let mut running: Vec<_> = ["ipatool", "idevice_id", "ideviceinfo", "ideviceinstaller"]
            .iter()
            .filter_map(|tool| {
                Command::new(dir.join(tool))
                    .arg("--version")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok()
            })
            .collect();
        while !running.is_empty() && started.elapsed() < FIRST_RUN_LIMIT {
            std::thread::sleep(Duration::from_millis(20));
            running.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        }
    });
}

/// `on_tick` получает новую порцию вывода либо пустую строку раз в полсекунды.
pub fn run(
    tool: &str,
    args: &[&str],
    limit: Duration,
    mut on_tick: impl FnMut(&str),
) -> Result<Output, String> {
    wait_for_first_run_check();
    let mut child = Command::new(find_tool(tool)?)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{tool} не запустился: {e}"))?;

    let (tx, rx) = mpsc::channel::<(bool, Vec<u8>)>();
    let pump = |mut r: Box<dyn Read + Send>, is_out: bool, tx: mpsc::Sender<(bool, Vec<u8>)>| {
        std::thread::spawn(move || {
            let mut buf = [0u8; 16384];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 || tx.send((is_out, buf[..n].to_vec())).is_err() {
                    break;
                }
            }
        });
    };
    pump(Box::new(child.stdout.take().expect("stdout перехвачен")), true, tx.clone());
    pump(Box::new(child.stderr.take().expect("stderr перехвачен")), false, tx);

    let started = Instant::now();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok((is_out, chunk)) => {
                on_tick(&String::from_utf8_lossy(&chunk));
                if is_out { &mut stdout } else { &mut stderr }.extend(chunk);
            }
            Err(RecvTimeoutError::Timeout) => on_tick(""),
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{tool} не ответил за {} с", limit.as_secs()));
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    Ok(Output {
        ok: status.success(),
        stdout,
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}
