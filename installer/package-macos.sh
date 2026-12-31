#!/bin/sh
# Builds an unsigned .dmg from target/release/gtr. Usage: package-macos.sh <version>
set -eu
v=$1
stage=$(mktemp -d)
app="$stage/open-gtr.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources" dist
cp target/release/gtr "$app/Resources/gtr"
# Run in Terminal so that the server can be seen and stopped.
printf '#!/bin/sh\nexec open -a Terminal "$(dirname "$0")/../Resources/gtr"\n' > "$app/MacOS/open-gtr"
chmod 755 "$app/MacOS/open-gtr" "$app/Resources/gtr"
printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict><key>CFBundleName</key><string>open-gtr</string><key>CFBundleIdentifier</key><string>com.opengtr.app</string><key>CFBundleExecutable</key><string>open-gtr</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>%s</string></dict></plist>\n' "$v" > "$app/Info.plist"
ln -s /Applications "$stage/Applications"
hdiutil create -volname open-gtr -srcfolder "$stage" -ov -format UDZO dist/open-gtr-macos-arm64.dmg
