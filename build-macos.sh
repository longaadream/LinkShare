#!/bin/sh
# Create a local, ad-hoc signed app using Apple's tools. No system install.
set -eu
cd "$(dirname "$0")"
if [ "$(uname -s)" != Darwin ]; then
    echo "Run this script on macOS with Xcode Command Line Tools and Rust installed." >&2
    exit 1
fi
dest="${CARGO_TARGET_DIR:-target}"
export MACOSX_DEPLOYMENT_TARGET=12.0
mkdir -p "$dest"
out="$(mktemp -d "$dest/linkshare-native.XXXXXXXX")"
app="$out/LinkShare.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/licenses"
if [ "${1:-}" = "--universal" ]; then
    cargo build --release --locked --bin linkshare --target aarch64-apple-darwin --target x86_64-apple-darwin
    lipo -create "$dest/aarch64-apple-darwin/release/linkshare" "$dest/x86_64-apple-darwin/release/linkshare" -output "$app/Contents/MacOS/linkshare"
    mkdir -p "$app/Contents/Helpers"
    # Upstream macOS 0.6.2 binaries, verified before extraction. See vendor/LICENSE-pcap2socks.txt.
    for arch in aarch64 amd64; do
        case "$arch" in
            aarch64) sha=4053b9228b0e719acb80d0e7ceaa70362d868a4a06dd342c12d4fcaed5f2f6d1 ;;
            amd64) sha=6f7eeabe63e9b6856c909b9cd691b3771f0e95ec83f56768c4b91f125ec383d5 ;;
        esac
        file="pcap2socks-v0.6.2-macos-$arch.zip"
        curl --fail --location --proto '=https' --retry 3 --max-time 120 -o "$out/$file" "https://github.com/zhxie/pcap2socks/releases/download/v0.6.2/$file"
        (cd "$out" && printf '%s  %s\n' "$sha" "$file" | shasum -a 256 -c -)
        unzip -p "$out/$file" pcap2socks > "$out/helper-$arch"
    done
    helper="$app/Contents/Helpers/pcap2socks"
    lipo -create "$out/helper-aarch64" "$out/helper-amd64" -output "$helper"
    chmod 755 "$app/Contents/MacOS/linkshare" "$helper"
    lipo "$app/Contents/MacOS/linkshare" -verify_arch arm64 x86_64
    lipo "$helper" -verify_arch arm64 x86_64
    codesign --force --sign - "$helper"
else
    cargo build --release --locked --bin linkshare
    install -m 755 "$dest/release/linkshare" "$app/Contents/MacOS/linkshare"
fi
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
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key>
  <string>在你选定的局域网网卡上向其他设备提供网络共享。</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
if [ "${1:-}" = "--universal" ]; then
    ditto -c -k --keepParent --norsrc "$app" "$out/LinkShare-2.2-macOS-Universal.zip"
fi
printf '%s\n' "$app"
