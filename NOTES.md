# Tiles Snow: handover

Snow falls over the desktop and piles up on open windows and at the bottom of the screen. The Windows app is finished (1.7.0, tag `v1.7.0`; called Snow Window up to 1.6.2). See README.md for building it.

## Next: a Mac version

Not started. The plan is to work on it on the owner's Mac, then decide what comes after. Keep the Windows version working.

What depends on Windows:

| File | What it does | On the Mac |
|---|---|---|
| `snow.rs`, `pile.rs`, `sprites.rs`, `panel.rs` | snow and pile physics, flake shapes, menu logic | should carry over (`panel.rs` uses `art.rs` for drawing) |
| `settings.rs` | settings and saved looks | carries over; needs a Mac folder, and one test uses a Windows-only file call |
| `art.rs` | menu drawing | carries over except the fonts, which come from Windows (Palatino Linotype via GDI) |
| `stage.rs` | ties windows, snow and drawing together | mostly rewrite |
| `desktop.rs` | finds windows and monitors | rewrite |
| `gfx.rs`, `shaders.hlsl` | Direct3D drawing into a click-through overlay | rewrite (Metal) |
| `audio.rs` | hears the music the PC plays | the beat finder carries over, the capture does not |
| `main.rs` | menu window, tray icon, autostart, one copy only | rewrite |
| `build.rs` | compiles shaders and the icon with Windows' own compiler | Windows only |

The `windows` dependency in Cargo.toml has to be limited to Windows targets, and the modules split accordingly, before anything compiles on a Mac. A good first step is to get the portable modules and their tests passing there.

Not checked on a real Mac yet (verify before relying on it): reading other apps' window positions, a click-through overlay above all windows, and the permission needed to hear system audio.

## What the owner chose for the Windows app

- Pixel snow is 8-bit by default and falls straight. Smooth and 24-bit are choices. 24-bit clumps are single solid pieces.
- Piles ride along with a dragged window and fall when it closes or is minimized, as pieces of the pile, not dots. No spikes when the cursor plays with them. Falling snow does not run over the sides of a window.
- Snow pushed off a window leaves as small neat grains, not ragged chunks, as fast as the cursor and the way it goes.
- Little build-up by default, small pixels, smooth gusts.
- The menu is a fantasy spell book: pixelated but neat, not chunky. It resizes and maximizes like any window and arranges itself to fit (`Panel::fit`, `art::book` and `art::resize`, which should carry over; the window frame is Windows-only code in `main.rs`).
- As light on processor and memory as possible (Windows: about 23 ms of processor time per second, 5 to 7 MB).
- Extras wanted: wind that follows music, mouse play, gusts, melting, presets and saved looks, start at login, all monitors, hide from screen sharing. An on/off hotkey was offered and not chosen.

## Windows version: never tested

A real second monitor, a real change of display scaling, a monitor above 240 Hz, an auto-hiding taskbar, wind from real songs, sweeping snow with a real mouse, a non-English Windows. All monitors share the main monitor's scaling.

## Git

Older commits use the placeholder `friz <friz@localhost>`. Ask the owner which name and email to use on the Mac.
