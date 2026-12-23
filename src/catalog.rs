//! Приложения, удалённые из App Store: их нет в поиске и покупках, нужен ID.

use crate::model::HiddenApp;
use crate::model::{Rights, NO_RIGHTS};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Банки, которых нет в App Store на 23.12.2026. Номера взяты из адресов страниц App Store
/// в web.archive.org и сверены с itunes.apple.com/lookup (магазины ru и us).
const BANKS: &[(u64, &str)] = &[
    (472951966, "ВТБ Онлайн"),
    (1065481008, "ВТБ Бизнес (ВТБ24)"),
    (1199445530, "ВТБ Бизнес Онлайн"),
    (1478618457, "ВТБ Бизнес Lite"),
    (1364026756, "ВТБ Мои Инвестиции"),
    (921560840, "ВТБ (Банк Москвы)"),
    (434391123, "СберБанк для iPad"),
    (899985834, "СберБизнес"),
    (1554633917, "СберИнвестор"),
    (1241911264, "Сбербанк Инвестор"),
    (899525659, "СберСпасибо"),
    (1490584292, "СберСпасибо (новое)"),
    (1218364786, "СберМобайл"),
    (1031837973, "Т-Бизнес, Тинькофф Бизнес"),
    (1183786286, "Т-Инвестиции, Тинькофф Инвестиции"),
    (1255182214, "Т-Мобайл, Тинькофф Мобайл"),
    (1383699618, "Тинькофф Джуниор"),
    (1187815798, "Альфа-Инвестиции"),
    (1146857772, "Альфа-Капитал"),
    (1208055056, "Халва, Совкомбанк"),
    (914441415, "Совкомбанк"),
    (1139686197, "Совкомбанк Бизнес"),
    (1510556600, "Совкомбанк Инвестиции"),
    (1406492297, "Газпромбанк"),
    (548000415, "ПСБ, Промсвязьбанк"),
    (1071051224, "ПСБ Мой бизнес"),
    (909649844, "Банк Открытие"),
    (1323971242, "Открытие Инвестиции"),
    (1438090038, "Росбанк Онлайн"),
    (948687505, "Росбанк Онлайн (старое)"),
    (1184367593, "МТС Банк, МТС Деньги"),
    (497905150, "МТС Банк (старое)"),
    (1496310298, "МТС Банк Бизнес"),
    (808733030, "Уралсиб Онлайн"),
    (1447352042, "Уралсиб Бизнес"),
    (979116495, "Почта Банк"),
    (1339106923, "Почта Банк Бизнес"),
    (1135404935, "МКБ Онлайн"),
    (943343031, "ОТП Кредит"),
    (608183239, "ОТПдирект"),
    (1207310860, "ОТП Бизнес"),
    (922855072, "Хоум Кредит Банк"),
    (1083085558, "Ренессанс Банк"),
    (523105309, "Банк Русский Стандарт"),
    (6446702225, "Русский Стандарт Онлайн"),
    (1313692875, "Россельхозбанк Бизнес"),
    (965880294, "СМП Банк"),
    (1439418853, "СМП Бизнес"),
    (787144251, "УБРиР"),
    (1023645520, "Ак Барс Онлайн"),
    (1187159866, "Зенит Онлайн"),
    (685836335, "Банк Авангард"),
    (1292190302, "Новикомбанк"),
    (895017259, "Локо-Банк"),
    (911358815, "СКБ-Банк"),
    (903786823, "Точка Банк"),
    (1044155034, "Модульбанк"),
    (1225153051, "Банк ДОМ.РФ"),
    (1260949717, "Банк Кольцо Урала"),
    (1150247772, "Банк Левобережный"),
    (834905343, "Банк Союз"),
    (1492869556, "Банк Союз Онлайн"),
    (1454511432, "Банк Хлынов"),
    (1439203732, "Банк Солидарность"),
    (1531320934, "Банк Екатеринбург"),
    (1535767566, "ЮMoney"),
    (468731698, "Яндекс.Деньги"),
];

pub fn builtin() -> Vec<HiddenApp> {
    [
        (492224193, "СберБанк (оригинал)", "ru.sberbank.onlineiphone", "12.15.0 работает на iOS 27.3"),
        (455652438, "Т-Банк, Тинькофф (оригинал)", "ru.tcsbank.mobileclient", "6.13.5 работает на iOS 27.3"),
        (353127685, "Альфа-Банк (оригинал)", "com.alfabank.app", "12.14.1, март 2022"),
        (555970430, "Альфа-Бизнес (оригинал)", "com.alfabank.alfabusiness", "12.3.1, апрель 2022"),
        (564177498, "ВКонтакте (VK)", "com.vk.vkclient", "8.183.1 ставится на iOS 27.3"),
        (511310430, "Почта Mail", "ru.mail.mail", "15.92.0 ставится на iOS 27.3"),
        (696551382, "Облако Mail", "ru.mail.cloud", "9.92.0 ставится на iOS 27.3"),
        (6769745089, "Семейный Онлайн (Сбер)", "", "июнь 2026"),
        (6836889555, "Вслед (Сбер)", "", "декабрь 2026"),
        (6827105501, "Strata Archeology (Т-Банк)", "", "декабрь 2026"),
        (6755696667, "Life Compass (Альфа-Банк)", "", "декабрь 2026"),
    ]
    .into_iter()
    .chain(BANKS.iter().map(|&(id, name)| (id, name, "", "")))
    .map(|(id, name, bundle, note)| HiddenApp {
        id,
        name: name.into(),
        bundle_id: bundle.into(),
        note: note.into(),
    })
    .collect()
}

/// Встроенный список и свой, без повторов по ID.
pub fn merged(custom: &[HiddenApp]) -> Vec<HiddenApp> {
    let builtin = builtin();
    let own: Vec<HiddenApp> =
        custom.iter().filter(|c| !builtin.iter().any(|b| b.id == c.id)).cloned().collect();
    builtin.into_iter().chain(own).collect()
}

pub fn default_path() -> PathBuf {
    home().join("Library/Application Support/ipadesk/catalog.json")
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

pub fn load(path: &Path) -> Result<Vec<HiddenApp>, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("Каталог {} повреждён: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Каталог не читается: {e}")),
    }
}

pub fn rights_path() -> PathBuf {
    default_path().with_file_name("rights.json")
}

/// Почта Apple ID -> номер приложения -> число версий; None: прав нет.
type RightsFile = BTreeMap<String, BTreeMap<u64, Option<usize>>>;

fn read_rights(path: &Path) -> RightsFile {
    // Это кэш: если файл пропал или повреждён, права просто проверяются заново.
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn load_rights(path: &Path, email: &str) -> Rights {
    let saved = read_rights(path).remove(email).unwrap_or_default();
    saved.into_iter().map(|(id, n)| (id, n.ok_or_else(|| NO_RIGHTS.to_owned()))).collect()
}

pub fn save_rights(path: &Path, email: &str, rights: &Rights) -> Result<(), String> {
    let known = rights
        .iter()
        .filter_map(|(id, r)| match r {
            Ok(n) => Some((*id, Some(*n))),
            Err(e) if e == NO_RIGHTS => Some((*id, None)),
            Err(_) => None,
        })
        .collect();
    let mut all = read_rights(path);
    all.insert(email.to_owned(), known);
    write_json(path, &all)
}

pub fn save(path: &Path, apps: &[HiddenApp]) -> Result<(), String> {
    write_json(path, apps)
}

fn write_json<T: serde::Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(value)?)
    };
    write().map_err(|e| format!("Файл {} не сохранён: {e}", path.display()))
}
