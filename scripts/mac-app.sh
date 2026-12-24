#!/bin/sh
# Builds target/Snow Window.app.
#   scripts/mac-app.sh          the app
#   scripts/mac-app.sh listen   an app that only checks whether music is heard, and prints the result. It plays nothing you can hear,
#                               but macOS asks for permission to listen.
set -e
cd "$(dirname "$0")/.."
name="Snow Window" id=local.snow-window run=target/release/snow-window
if [ "$1" = listen ]; then
	name="Snow Window Test" id=local.snow-window.test
	run=$(cargo test --no-run 2>&1 | sed -n 's/.*unittests.*(\(.*\))$/\1/p')
else
	cargo build --release
fi
app="target/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$run" "$app/Contents/MacOS/snow-window"
cat > "$app/Contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>$name</string>
	<key>CFBundleIdentifier</key><string>$id</string>
	<key>CFBundleExecutable</key><string>snow-window</string>
	<key>CFBundleIconFile</key><string>icon</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)</string>
	<key>LSMinimumSystemVersion</key><string>14.2</string>
	<key>LSUIElement</key><true/>
	<key>LSMultipleInstancesProhibited</key><true/>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key><true/>
	<key>NSAudioCaptureUsageDescription</key><string>Music Wind lets the snow sway to the music your Mac plays. No sound is kept. You can turn it off in the menu, under Wind.</string>
</dict>
</plist>
END
# The icon is the one from build.rs, with hard edges at every size.
icons=target/icon.iconset
mkdir -p "$icons"
python3 - "$icons" <<'END'
import re, struct, sys, zlib
source = open("build.rs").read()
rows = re.findall(r'b"([.Wibn]{16})"', source)
colors = {c: int(v, 0) for c, v in re.findall(r"\(b'(.)', (\w+)\)", source)}
def png(size):
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    pixel = lambda c: struct.pack(">I", colors[c] << 8 | (0 if c == "." else 255))
    data = b"".join(b"\0" + b"".join(pixel(rows[y * 16 // size][x * 16 // size]) for x in range(size)) for y in range(size))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", size, size, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(data)) + chunk(b"IEND", b"")
for size in 16, 32, 128, 256, 512:
    open(f"{sys.argv[1]}/icon_{size}x{size}.png", "wb").write(png(size))
    open(f"{sys.argv[1]}/icon_{size}x{size}@2x.png", "wb").write(png(size * 2))
END
iconutil -c icns -o "$app/Contents/Resources/icon.icns" "$icons"
codesign --force --sign - "$app"
echo "$app"
if [ "$1" = listen ]; then
	open -W --stdout target/listen.txt --stderr target/listen.txt "$app" --args --ignored --nocapture audio::tests::listen
	cat target/listen.txt
fi
