//! Вход в Apple ID. Пароль вводится в запрос ipatool через псевдотерминал,
//! поэтому не попадает в список процессов, файлы и журналы.

use crate::model::{parse_ipatool, Account};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(10 * 60);

/// `need_code(true)` означает, что прошлый код не подошёл.
pub fn login(
    ipatool: &Path,
    email: &str,
    password: String,
    codes: &Receiver<String>,
    mut need_code: impl FnMut(bool),
) -> Result<Account, String> {
    let err = |e: &dyn std::fmt::Display| format!("Не удалось запустить вход: {e}");
    let pty = native_pty_system()
        .openpty(PtySize { rows: 24, cols: 1000, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| err(&e))?;
    let mut cmd = CommandBuilder::new(ipatool);
    cmd.args(["auth", "login", "--email", email, "--format", "json"]);
    let mut child = pty.slave.spawn_command(cmd).map_err(|e| err(&e))?;
    drop(pty.slave);
    let mut reader = pty.master.try_clone_reader().map_err(|e| err(&e))?;
    let mut writer = pty.master.take_writer().map_err(|e| err(&e))?;

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut password = Some(password);
    let mut all: Vec<u8> = Vec::new();
    let mut seen = 0;
    let started = Instant::now();
    let result = loop {
        if started.elapsed() > LIMIT {
            break Err("Apple не ответила за 10 минут".to_owned());
        }
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(chunk) => all.extend(chunk),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
        let fresh = String::from_utf8_lossy(&all[seen..]).into_owned();
        let answer = if fresh.contains("enter password: ") {
            password.take()
        } else if fresh.contains("enter 2FA code: ") || fresh.contains("please try again: ") {
            need_code(fresh.contains("please try again: "));
            match codes.recv_timeout(LIMIT) {
                Ok(code) => Some(code),
                Err(_) => break Err("Вход отменён".to_owned()),
            }
        } else {
            continue;
        };
        seen = all.len();
        let Some(answer) = answer else { break Err("Неверный Apple ID или пароль".to_owned()) };
        if let Err(e) = writer.write_all(format!("{answer}\n").as_bytes()).and_then(|()| writer.flush()) {
            break Err(err(&e));
        }
    };
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result?;

    let v = parse_ipatool(&String::from_utf8_lossy(&all[seen..]))?;
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    if v.get("success").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err("Apple не подтвердила вход".into());
    }
    Ok(Account { email: get("email"), name: get("name") })
}
