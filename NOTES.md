# Tiles Snow: handover

Snow falls over the desktop and piles up on open windows and at the bottom of the screen. The Windows app is finished (1.8.0, not tagged yet; 1.7.1 is tag `v1.7.1`; called Snow Window up to 1.6.2). The Mac app has every feature and builds, but is young: see "Mac version: never tested". See README.md for building either.

## Two systems, one program

Most files are shared. Four have a twin for the Mac in `src/mac`, which `main.rs` picks by the same module name, so the rest of the code never asks where it runs:

| File | Windows | Mac |
|---|---|---|
| `app.rs` | menu window, tray icon, autostart, one copy only | the same with AppKit; autostart is a LaunchAgent, one copy only comes from Info.plist |
| `desktop.rs` | finds windows and monitors | window list of Core Graphics, needs no permission |
| `gfx.rs` | Direct3D, `shaders.hlsl` | Metal, `shaders.metal`, compiled when the app starts |
| `audio.rs` | hears the music (WASAPI loopback) | Core Audio tap, needs a permission |

`stage.rs` lists nothing special for either; what it calls in these four is what both twins have to offer. A change to a shader or to `Frame` has to be made in both shader files. The letters of the menu come from GDI in `art.rs` on Windows and from `mac/letters.rs` on the Mac. `here!(windows, mac)` in `settings.rs` picks words and factory settings.

`cargo check --tests --target x86_64-pc-windows-gnu` checks the Windows code on a Mac (after `rustup target add x86_64-pc-windows-gnu`). It cannot build or run it.

## What is different on the Mac, and why

- The snow lies in front of all windows but behind the Dock and the menu bar (window level 19).
- The Dock is one of the windows (`dock` in `mac/desktop.rs`), but `solid`: it lies in front of the snow, so every flake that meets it stops there. Snow from beside it may slide under it and stays there (the owner asked for that). The owner wants snow on it and beside it, and wants it to fall at once when the Dock goes. In full screen the Dock only visits, and macOS does not tell when it slides off, so then it holds no snow. A Dock that hides itself on the desktop is left out altogether. Where it is comes from a function Apple does not document (`CoreDockGetRect`); without it, the snow falls past.
- Many apps are used in full screen on a Mac, so only one that also keeps the display on, such as a video or game, pauses the snow. The others count as maximized.
- macOS does not say why a window left the screen. If the user went to another space within a second of it, its pile waits; otherwise it falls (`dropped` in `mac/desktop.rs`).
- Asking for the window list is slow. It is asked for every frame only while a mouse button is down or a window moves, otherwise about 11 times a second.
- Starting to listen waits until the user has answered macOS's question, so it happens on its own thread.
- Measured on the owner's Intel Mac with the display on and the menu closed: 107 to 123 ms of processor time per second (about 1.5% of it) and 32 to 35 MB. Moving the mouse over the menu adds about as much again, and memory goes up to about 70 MB. Most of it is Metal and macOS handing over 60 pictures a second; an empty picture costs nearly the same, so only fewer pictures would help much.

## Mac version: never tested

The owner has seen it snow and tried the menu. Untested: hearing music (`scripts/mac-app.sh listen`), going to another space and back, videos in full screen, a second monitor, dragging with a real mouse, a real login with Autostart, a Dock at the side or one that hides itself, a Mac with Apple's own processor or a camera notch, Hide on Share.

## Languages

Five: English, Русский, Deutsch, Français, Español (`src/lang.rs`). The English text stays in the code; `tr(lang, english)` looks up the word in `TABLE`, and a word with no row stays English. The chosen language is in `language.ini`, apart from the settings, so presets and saved looks never change it. Glyphs come from `art::letters()` (ASCII, Latin-1 and Cyrillic); a letter outside those has no picture and shows as `?`. `every_language_fits_the_menu` checks each word against its place. Chinese and Japanese need a font with those glyphs, which this menu does not have. The Mac side is not compiled on the Windows PC: check the Mac menu in Russian, since Palatino may lack Cyrillic.

## What the owner chose

- Pixel snow is 8-bit by default and falls straight. Smooth and 24-bit are choices. 24-bit clumps are single solid pieces.
- Piles ride along with a dragged window and fall when it closes or is minimized, as pieces of the pile, not dots. No spikes when the cursor plays with them. Falling snow does not run over the sides of a window.
- Snow pushed off a window leaves as small neat grains, not ragged chunks, as fast as the cursor and the way it goes.
- Little build-up by default, small pixels, smooth gusts.
- The menu is a fantasy spell book: pixelated but neat, not chunky. It resizes and maximizes like any window and arranges itself to fit (`Panel::fit`, `art::book` and `art::resize`, the window frame is in `app.rs`).
- As light on processor and memory as possible (Windows: about 23 ms of processor time per second, 5 to 7 MB).
- Extras wanted: wind that follows music, mouse play, gusts, melting, presets and saved looks, start at login, all monitors, hide from screen sharing. An on/off hotkey was offered and not chosen.

## Windows version: never tested

Checked on a PC on 2026-12-26 at `e47a803`, after the Mac version moved code around: `cargo test` 59 passed, `scripts\desktop-test.ps1` 48 of 49, where the lost tray icon check failed once and then passed three times (it has done that before). Never tested: a real second monitor, a real change of display scaling, a monitor above 240 Hz, an auto-hiding taskbar, wind from real songs, sweeping snow with a real mouse, a non-English Windows. All monitors share the main monitor's scaling.

## Git

Older commits use the placeholder `friz <friz@localhost>`. Ask the owner which name and email to use on the Mac.
