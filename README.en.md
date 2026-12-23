<p align="center"><img src="packaging/icon.png" width="160" alt="IPA Desk"></p>

# IPA Desk

[Русский](README.md) | **English**

A free, open-source Mac app. It installs apps you have already downloaded with your own Apple ID onto your iPhone, including apps that were later removed from the App Store.

## What it is for

- You have a new iPhone, but an app you need is no longer in the App Store.
- A restore from backup is stuck and apps never finish downloading.
- You need an older version of an app.
- You want to update or install many apps from your Mac.

## Features

- **On iPhone:** installed apps and available updates.
- **All my apps:** your Apple ID history, plus removed apps that Apple leaves out of it.
- **Removed from the App Store:** only the ones you once installed yourself.
- **App Store search:** find, get and install a free app.
- **Filters:** updates available, installed, not installed. There is an "Update all" button.
- **Versions:** pick one of the recent versions.
- **From a file:** install your own IPA.
- **Over a cable or Wi-Fi.**

The interface is in Russian only for now. Translations are welcome.

## Install

### Prebuilt app

For Macs with Apple silicon (M1 or later). Everything is included; you do not need Homebrew or Terminal.

1. Download `IPA-Desk-macos-arm64.zip` from the [latest release](https://github.com/sasha0basha-01/ipadesk/releases/latest), unzip it and move IPA Desk to Applications.
2. Open the app. macOS warns that it cannot verify it, because the build has no paid Apple Developer signature. Close the warning.
3. Open System Settings → Privacy & Security, find IPA Desk near the bottom and click Open Anyway. You only do this once.

The very first launch can take up to a minute while macOS checks the included tools.

Prefer not to trust someone else's build? Build it yourself and there is no warning.

### Build from source

1. Install [Homebrew](https://brew.sh) and the build tools:

   ```bash
   brew install rust cmake pkgconf
   ```

2. Get the code:

   ```bash
   git clone https://github.com/sasha0basha-01/ipadesk.git
   ```

3. Build the app (takes a few minutes). The script downloads the tools' sources, verifies their checksums and builds them:

   ```bash
   ./ipadesk/packaging/build-app.sh
   ```

4. Move `ipadesk/dist/IPA Desk.app` to Applications.

## How to use

1. Connect the iPhone with a cable, unlock it and tap Trust.
2. Click «Войти в Apple ID» (Sign in) and enter the code from your Apple device.
3. Wait while the app checks for removed apps. The first check takes a few minutes; after that the answers are remembered.
4. Choose an app and click «Установить» (Install) or «Выбрать версию…» (Choose version).

To work without a cable, click «Включить Wi-Fi» (Enable Wi-Fi) once. After that the iPhone must be unlocked and on the same network as the Mac.

**If an app will not install** and the iPhone shows its grey icon from an unfinished restore, delete that icon and try again. This also discards the backup data for that app.

## How removed apps are found

Apple drops some removed apps from the purchase history. If you know an app's App Store number, though, you can still ask whether this Apple ID has downloaded it. IPA Desk gets the numbers from:

1. the built-in catalog, [`src/catalog.rs`](src/catalog.rs), currently mostly Russian apps;
2. the connected iPhone, which stores the number of every installed app. Connect your old phone and IPA Desk will find apps the catalog does not have;
3. iPhone backups on this Mac made by Finder or iMazing, which helps when the old phone is gone;
4. an App Store link you paste yourself.

For a backup on an external drive, click «Выбрать папку с копией iPhone…» (Choose iPhone backup folder). macOS blocks apps from reading Finder's backup folder. To let IPA Desk read it, turn on Full Disk Access for it in System Settings → Privacy & Security, then reopen the app.

You only see apps you have rights to and apps you added by hand.

**Know the number of a removed app that is missing?** Open an issue or add it to `src/catalog.rs`.

## Limitations

- If you never downloaded an app with your Apple ID, you cannot install it once it is removed. IPA Desk does not bypass Apple's protection.
- An old version may not run on a new iOS, or its service may demand an update.
- IPA Desk treats an app as removed if it is missing from both the Russian and US App Stores. An app sold only in another country's store will therefore also be listed as removed. You can still install it.
- Tested on an Apple Silicon Mac with macOS 26 and an iPhone with iOS 27.3. Not tested on Intel.

## Privacy and security

- IPA Desk has no server of its own. It talks only to Apple.
- Your password is passed to `ipatool`, which keeps the sign-in data in the macOS keychain. IPA Desk does not store the password.
- To learn which apps were removed, IPA Desk sends the App Store numbers of the apps on the iPhone and in its backups to Apple's public lookup (`itunes.apple.com/lookup`).
- From backups IPA Desk reads only `Info.plist`, which lists the apps. It does not open messages, photos or other data, and it does not need the backup password.
- `~/Library/Application Support/ipadesk` holds your own list and the check results, including your Apple ID address.
- Downloaded IPA files of removed apps stay in `~/Downloads/iPhone-ipa`. Do not share them: they are tied to your Apple ID.

## Based on

- **[ipatool-sapfix](https://github.com/maksimryabkin/ipatool-sapfix)** by [@maksimryabkin](https://github.com/maksimryabkin) is where this project started. It got `ipatool` working again on the Mac after Apple changed sign-in and error 403 appeared.
- **[ipatool](https://github.com/majd/ipatool)** by [@majd](https://github.com/majd) now supports the new sign-in too, so IPA Desk runs on the official version. It handles sign-in, history and downloads.
- **[libimobiledevice](https://libimobiledevice.org)** and `ideviceinstaller` talk to the iPhone and install apps.
- **[egui](https://github.com/emilk/egui)** draws the window.

Thanks to their authors.

The prebuilt app includes the tools as separate files (`Contents/Helpers`). `ipatool` comes unchanged from its official release; the rest is built from unmodified official sources by [`packaging/build-tools.sh`](packaging/build-tools.sh). License texts are inside the app in `Contents/Resources/Licenses`, and the sources are attached to each release.

## Development

```bash
cargo test
```

Check the connection to Apple and the iPhone without installing anything:

```bash
cargo run -- --check
```

Version history (in Russian): [CHANGELOG.md](CHANGELOG.md).

## License

[MIT](LICENSE): free to use, change and share. The included tools keep their own licenses: `ipatool` is MIT, `ideviceinstaller` is GPL-2.0 or later, the libimobiledevice libraries are LGPL-2.1 or later, OpenSSL is Apache-2.0 and libzip is BSD-3-Clause.

This project is not affiliated with Apple or with the owners of the apps mentioned. All names belong to their owners.
