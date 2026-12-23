//! Разрешение доступа к iPhone по Wi-Fi: то же, что галочка
//! «Показывать этот iPhone, если он подключён к Wi-Fi» в Finder.
//! Готовые утилиты libimobiledevice менять эту настройку не умеют.

use libloading::{Library, Symbol};
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;
use std::ptr::null_mut;

pub const DOMAIN: &str = "com.apple.mobile.wireless_lockdown";
pub const KEY: &str = "EnableWifiConnections";
const LOOKUP_USB: c_int = 1 << 1;

type Handle = *mut c_void;

fn open(name: &str) -> Result<Library, String> {
    let path = crate::process::bundled_here("lib")
        .into_iter()
        .chain(["/opt/homebrew/lib", "/usr/local/lib"].map(PathBuf::from))
        .map(|d| d.join(name))
        .find(|p| p.exists())
        .ok_or_else(|| format!("Не найдена {name}. Установите: brew install libimobiledevice"))?;
    // SAFETY: libimobiledevice не выполняет опасного кода при загрузке.
    unsafe { Library::new(path) }.map_err(|e| e.to_string())
}

/// Требует подключения кабелем: включить доступ по сети можно только так.
pub fn enable(udid: &str) -> Result<(), String> {
    let device_lib = open("libimobiledevice-1.0.dylib")?;
    let plist_lib = open("libplist-2.0.dylib")?;
    let c = |s: &str| CString::new(s).map_err(|e| e.to_string());
    let (udid, label, domain, key) = (c(udid)?, c("ipadesk")?, c(DOMAIN)?, c(KEY)?);
    let missing = |e: libloading::Error| e.to_string();

    // SAFETY: сигнатуры взяты из libimobiledevice.h, lockdown.h и plist.h.
    // Указатели освобождаются один раз; значение plist забирает lockdownd_set_value.
    unsafe {
        let device_new: Symbol<unsafe extern "C" fn(*mut Handle, *const c_char, c_int) -> c_int> =
            device_lib.get(b"idevice_new_with_options\0").map_err(missing)?;
        let device_free: Symbol<unsafe extern "C" fn(Handle) -> c_int> =
            device_lib.get(b"idevice_free\0").map_err(missing)?;
        let client_new: Symbol<unsafe extern "C" fn(Handle, *mut Handle, *const c_char) -> c_int> =
            device_lib.get(b"lockdownd_client_new_with_handshake\0").map_err(missing)?;
        let client_free: Symbol<unsafe extern "C" fn(Handle) -> c_int> =
            device_lib.get(b"lockdownd_client_free\0").map_err(missing)?;
        let set_value: Symbol<
            unsafe extern "C" fn(Handle, *const c_char, *const c_char, Handle) -> c_int,
        > = device_lib.get(b"lockdownd_set_value\0").map_err(missing)?;
        let new_bool: Symbol<unsafe extern "C" fn(u8) -> Handle> =
            plist_lib.get(b"plist_new_bool\0").map_err(missing)?;

        let mut device = null_mut();
        if device_new(&mut device, udid.as_ptr(), LOOKUP_USB) != 0 {
            return Err("Подключите iPhone кабелем, чтобы включить Wi-Fi".into());
        }
        let mut client = null_mut();
        let opened = client_new(device, &mut client, label.as_ptr());
        let result = if opened == 0 {
            let code = set_value(client, domain.as_ptr(), key.as_ptr(), new_bool(1));
            client_free(client);
            if code == 0 { Ok(()) } else { Err(format!("iPhone не принял настройку Wi-Fi (код {code})")) }
        } else {
            Err("Разблокируйте iPhone и нажмите «Доверять»".into())
        };
        device_free(device);
        result
    }
}
