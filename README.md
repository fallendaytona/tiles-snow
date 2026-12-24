# Tiles Snow

Snow that falls over the Windows desktop and piles up on open windows and at the bottom of the screen.
One small program, nothing to install: start `Tiles Snow.exe` and its menu opens. After that, the menu opens from the icon next to the clock. It resizes, maximizes and snaps like any window.

## Build

Needs [Rust](https://rustup.rs). It was made with Rust 1.100 and the GNU toolchain (`rustup default stable-x86_64-pc-windows-gnu`), which works without Visual Studio.

```
cargo build --release
```

For a copy to give to others, first set `$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"`, or your user folder's path ends up inside the program.

The new program is `target\release\tiles-snow.exe`. Quit the running one, then copy it over `Tiles Snow.exe`.

## Check

The code, in a few seconds:

```
cargo test
```

The finished program on the real desktop, in less than a minute. It opens test windows and works the menu; mouse and keyboard should rest meanwhile. Your own settings are not touched.

```
powershell -ExecutionPolicy Bypass -File scripts\desktop-test.ps1 -Exe target\release\tiles-snow.exe
```

Pictures of the menu, of every preset and of snow in motion, to look at (about 220 MB, in the folder you name):

```
$env:SNOW_PICTURES = mkdir -Force "$env:TEMP\snow-pictures"
cargo test -- --ignored tabs pictures films
```

## Go back to an older version

Every version has a tag. This gives you the source of 1.3.0 to build; `git checkout main` leads back to the newest.

```
git checkout v1.3.0
```

## What it leaves on the PC

- `%APPDATA%\Tiles Snow`: `settings.ini`, and `slot1.ini` to `slot5.ini` for your saved looks. Plain text; a missing or broken line means the factory setting.
- Up to 1.6.2 the program was called Snow Window. Its folder and autostart entry are taken over on the first start.
- With Autostart on, an entry named "Tiles Snow" under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. Switch Autostart off before you delete the program.

Each file in `src` says in its first line what it is for.

## License

[MIT](LICENSE). Libraries built into the program: [notices](THIRD-PARTY-NOTICES.md).

## Microsoft Store package

`packaging\make-package.ps1` builds it; the top of the script says what it needs.
