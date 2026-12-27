# Tiles Snow

Snow that falls over the desktop of Windows or macOS and piles up on open windows and at the bottom of the screen.
One small program, nothing to install: start `Tiles Snow.exe`, or `Tiles Snow.app` on a Mac, and its menu opens. After that, the menu opens from the icon next to the clock. It resizes and maximizes like any window.

![8-bit snow piling up on open windows](screenshots/8bit.png)

![The menu](screenshots/menu.png)

| 24-bit | Smooth |
|---|---|
| ![24-bit snow](screenshots/24bit.png) | ![Smooth snow](screenshots/smooth.png) |

## Build on Windows

Needs [Rust](https://rustup.rs). It was made with Rust 1.100 and the GNU toolchain (`rustup default stable-x86_64-pc-windows-gnu`), which works without Visual Studio.

```
cargo build --release
```

For a copy to give to others, first set `$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"`, or your user folder's path ends up inside the program.

The new program is `target\release\tiles-snow.exe`. Quit the running one, then copy it over `Tiles Snow.exe`.

## Build on a Mac

Needs [Rust](https://rustup.rs) and Apple's command line tools (`xcode-select --install`). It runs on macOS 14.2 and later.

```
scripts/mac-app.sh
```

The result is `target/Tiles Snow.app`. Quit the running one, then copy it to Applications. It fits the kind of processor it was built on, Intel or Apple's own.

The app is not signed by a known developer. On the Mac that built it, it starts right away; on any other, macOS refuses it at first, and it has to be allowed under System Settings > Privacy & Security.

The first time music plays, macOS asks whether Tiles Snow may listen, for the wind that follows music. No is fine: everything else works. It asks again after every new build.

## Check

The code, in a few seconds:

```
cargo test
```

The finished Windows program on the real desktop, in less than a minute. It opens test windows and works the menu; mouse and keyboard should rest meanwhile. Your own settings are not touched.

```
powershell -ExecutionPolicy Bypass -File scripts\desktop-test.ps1 -Exe target\release\tiles-snow.exe
```

Pictures of the menu, of every preset and of snow in motion, to look at (about 220 MB, in the folder you name):

```
$env:SNOW_PICTURES = mkdir -Force "$env:TEMP\snow-pictures"
cargo test -- --ignored tabs pictures films
```

On a Mac, `SNOW_PICTURES=$(mktemp -d)` goes in front of `cargo` instead. Whether the Mac app hears music (it plays drums too quiet to notice):

```
scripts/mac-app.sh listen
```

## Go back to an older version

Every version has a tag. This gives you the source of 1.3.0 to build; `git checkout main` leads back to the newest.

```
git checkout v1.3.0
```

## What it leaves on the computer

- `%APPDATA%\Tiles Snow`, on a Mac `~/Library/Application Support/Tiles Snow`: `settings.ini`, and `slot1.ini` to `slot5.ini` for your saved looks. Plain text; a missing or broken line means the factory setting.
- Up to 1.6.2 the program was called Snow Window. Its folder and autostart entry are taken over on the first start.
- With Autostart on, an entry named "Tiles Snow" under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`, on a Mac the file `~/Library/LaunchAgents/local.snow-window.plist`. Switch Autostart off before you delete the program.

Each file in `src` says in its first line what it is for.

## License

[MIT](LICENSE). Libraries built into the program: [notices](THIRD-PARTY-NOTICES.md).

## Microsoft Store package

`packaging\make-package.ps1` builds it; the top of the script says what it needs.
