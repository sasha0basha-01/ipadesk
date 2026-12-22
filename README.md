# IPA Desk

Программа для Mac: вход в Apple ID, список приложений на iPhone, список доступных и установка.

- App Store: [ipatool](https://github.com/majd/ipatool). iPhone: `ideviceinstaller` (libimobiledevice).
- Нужны: `brew install ipatool ideviceinstaller`, для сборки `brew install rust`.
- Сборка: `packaging/build-app.sh`. Тесты: `cargo test`. Проверка связи (только чтение): `ipadesk --check`.

Поставить можно только приложения, на которые у Apple ID есть права. Удалённые из App Store
приложения не видны в покупках, поэтому добавляются по ID на вкладке «Удалённые из App Store».
Свой список хранится в `~/Library/Application Support/ipadesk/catalog.json`.
IPA удалённых приложений сохраняются в `~/Downloads/iPhone-ipa`.

Пароль вводится в запрос ipatool через псевдотерминал и программой не сохраняется;
сессию хранит ipatool в связке ключей macOS.
