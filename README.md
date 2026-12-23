# IPA Desk

Программа для Mac: вход в Apple ID, список приложений на iPhone, список доступных и установка.

- App Store: [ipatool](https://github.com/majd/ipatool). iPhone: `ideviceinstaller` (libimobiledevice).
- Нужны: `brew install ipatool ideviceinstaller`, для сборки `brew install rust`.
- Сборка: `packaging/build-app.sh`. Тесты: `cargo test`. Проверка связи (только чтение): `ipadesk --check`.

Поставить можно только приложения, на которые у Apple ID есть права. Удалённые из App Store
приложения Apple в покупках не показывает: программа сама добавляет их туда из каталога
(`src/catalog.rs`) и своего списка. Нет в каталоге: вставьте ссылку App Store или ID.
Свой список хранится в `~/Library/Application Support/ipadesk/catalog.json`.
IPA удалённых приложений сохраняются в `~/Downloads/iPhone-ipa`.

## Wi-Fi

Один раз подключите iPhone кабелем и нажмите «Включить Wi-Fi» (то же, что галочка Wi-Fi в Finder).
Дальше iPhone появляется в списке сам, если он разблокирован и в одной сети с Mac.
Если доступны оба пути, используется кабель.

Пароль вводится в запрос ipatool через псевдотерминал и программой не сохраняется;
сессию хранит ipatool в связке ключей macOS.
