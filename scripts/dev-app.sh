#!/bin/sh
# 개발 확인용 앱 번들을 만든다. scripts/make-dev-cert.sh로 만든 개발 인증서가 있으면 그것으로 서명하고, 배포용은 아니다.
set -eu
cd "$(dirname "$0")/.."
. scripts/env.sh
(cd apps/desktop-ui && npm run -s build)
cargo build -q --profile fast -p operating-layer --features custom-protocol,selftest
# 시험은 "test" 사본으로 한다. 사용자가 쓰고 있는 dev-app 사본은 인자 없이 부를 때만 바꾼다.
app="target/${1:-dev}-app/Operating Layer.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# 실행 중인 파일을 덮어쓰지 않고 새 파일로 바꿔 놓는다.
cp "${CARGO_TARGET_DIR:-target}/fast/operating-layer" "$app/Contents/MacOS/operating-layer.new"
mv -f "$app/Contents/MacOS/operating-layer.new" "$app/Contents/MacOS/operating-layer"
cp apps/desktop-host/icons/icon.icns "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.operatinglayer.desktop</string>
<key>CFBundleDevelopmentRegion</key><string>ko</string>
<key>CFBundleLocalizations</key><array><string>ko</string><string>en</string></array>
<key>CFBundleAllowMixedLocalizations</key><true/>
<key>CFBundleName</key><string>Operating Layer</string>
<key>CFBundleExecutable</key><string>operating-layer</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.2.0</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppleEventsUsageDescription</key><string>연결한 음악 앱의 곡 정보를 보여 주고 재생을 조절할 때만 씁니다.</string>
<key>NSCalendarsFullAccessUsageDescription</key><string>‘오늘’에서 일정을 보여 주고 새 일정을 추가합니다. 일정을 밖으로 보내지 않습니다.</string>
<key>NSCalendarsUsageDescription</key><string>‘오늘’에서 일정을 보여 주고 새 일정을 추가합니다. 일정을 밖으로 보내지 않습니다.</string>
<key>NSLocalNetworkUsageDescription</key><string>같은 네트워크에 있는 내 기기를 찾아 클립보드와 파일을 주고받을 때만 사용합니다.</string>
<key>NSRemindersFullAccessUsageDescription</key><string>‘오늘’에서 할 일을 보여 주고 완료하거나 추가합니다. 할 일을 밖으로 보내지 않습니다.</string>
<key>NSRemindersUsageDescription</key><string>‘오늘’에서 할 일을 보여 주고 완료하거나 추가합니다. 할 일을 밖으로 보내지 않습니다.</string>
<key>NSSpeechRecognitionUsageDescription</key><string>고른 소리나 영상의 말을 이 Mac 안에서 글로 받아쓸 때만 씁니다. 소리를 밖으로 보내지 않습니다.</string>
<!-- What may be dropped on the icon in the Dock. "Alternate" never takes a file type away from the app that opens it now. -->
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>파일 도구로 다룰 파일</string><key>CFBundleTypeRole</key><string>Viewer</string><key>LSHandlerRank</key><string>Alternate</string>
<key>LSItemContentTypes</key><array><string>public.image</string><string>public.movie</string><string>public.audio</string><string>com.adobe.pdf</string><string>public.plain-text</string><string>org.openxmlformats.wordprocessingml.document</string><string>public.zip-archive</string></array>
</dict></array>
</dict></plist>
PLIST
if [ -e .toolchain/signing/dev.keychain-db ]; then
  scripts/dev-sign.sh "$app" 2>/dev/null
else
  codesign --force --sign - "$app" 2>/dev/null
fi
echo "$app"
