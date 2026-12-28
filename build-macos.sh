#!/bin/sh
# Create a local, ad-hoc signed app using Apple's tools. No system install.
set -eu
cd "$(dirname "$0")"
if [ "$(uname -s)" != Darwin ]; then
    echo "Run this script on macOS with Xcode Command Line Tools and Rust installed." >&2
    exit 1
fi
dest="${CARGO_TARGET_DIR:-target}"
cargo build --release --locked --bin linkshare
out="$(mktemp -d "$dest/linkshare-native.XXXXXXXX")"
app="$out/LinkShare.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/licenses"
install -m 755 "$dest/release/linkshare" "$app/Contents/MacOS/linkshare"
cp vendor/LICENSE-* vendor/NOTICE-* "$app/Contents/Resources/licenses/"
cp 使用说明.txt "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>LinkShare</string>
  <key>CFBundleDisplayName</key><string>LinkShare</string>
  <key>CFBundleIdentifier</key><string>dev.linkshare.desktop</string>
  <key>CFBundleExecutable</key><string>linkshare</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>2.2.0</string>
  <key>CFBundleShortVersionString</key><string>2.2.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key>
  <string>在你选定的局域网网卡上向其他设备提供网络共享。</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify "$app"
printf '%s\n' "$app"
