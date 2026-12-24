# Snow Window: handover

Snow falls over the desktop and piles up on open windows and at the bottom of the screen. The Windows app is finished (1.6.2, tag `v1.6.2`). The Mac app has every feature and builds, but is young: see "Mac version: never tested". See README.md for building either.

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

- The snow lies in front of all windows but behind the Dock and the menu bar (window level 19). "Bottom Is" is therefore Screen Edge from the start, with the pile behind the Dock.
- Many apps are used in full screen on a Mac, so only one that also keeps the display on, such as a video or game, pauses the snow. The others count as maximized.
- macOS does not say why a window left the screen. If the user went to another space within a second of it, its pile waits; otherwise it falls (`dropped` in `mac/desktop.rs`).
- Asking for the window list is slow. It is asked for every frame only while a mouse button is down or a window moves, otherwise about 11 times a second.
- Starting to listen waits until the user has answered macOS's question, so it happens on its own thread.
- About 90 ms of processor time per second on the owner's Intel Mac (1% of it) and 22 MB, about 70 MB while the menu is open. With the display asleep it was 115 ms and 35 to 75 MB; measure the finished app again with the display on. About 65 of the 90 ms are Metal and macOS handing over 60 pictures a second; an empty picture costs the same.

## Mac version: never tested

Nobody has looked at it on a real screen yet: the pictures were checked as the app hands them to the display, because the Mac was locked. Also untested: hearing music (`scripts/mac-app.sh listen`), going to another space and back, videos in full screen, a second monitor, dragging with a real mouse, a real login with Autostart, a Mac with Apple's own processor or a camera notch, Hide on Share.

## What the owner chose

- Pixel snow is 8-bit by default and falls straight. Smooth and 24-bit are choices. 24-bit clumps are single solid pieces.
- Piles ride along with a dragged window and fall when it closes or is minimized, as pieces of the pile, not dots. No spikes when the cursor plays with them. Falling snow does not run over the sides of a window.
- Snow pushed off a window leaves as small neat grains, not ragged chunks, as fast as the cursor and the way it goes.
- Little build-up by default, small pixels, smooth gusts.
- The menu is a fantasy spell book: pixelated but neat, not chunky. It resizes and maximizes like any window and arranges itself to fit (`Panel::fit`, `art::book` and `art::resize`, the window frame is in `app.rs`).
- As light on processor and memory as possible (Windows: about 23 ms of processor time per second, 5 to 7 MB).
- Extras wanted: wind that follows music, mouse play, gusts, melting, presets and saved looks, start at login, all monitors, hide from screen sharing. An on/off hotkey was offered and not chosen.

## Windows version: never tested

The code after 1.6.2 on a PC: the Mac version moved code between `main.rs`, `app.rs`, `stage.rs`, `gfx.rs`, `desktop.rs`, `audio.rs` and `beat.rs`. It compiles, but `cargo test` and `scripts\desktop-test.ps1` have to run on Windows before the next release. Also: a real second monitor, a real change of display scaling, a monitor above 240 Hz, an auto-hiding taskbar, wind from real songs, sweeping snow with a real mouse, a non-English Windows. All monitors share the main monitor's scaling.

## Git

Older commits use the placeholder `friz <friz@localhost>`. Ask the owner which name and email to use on the Mac.
