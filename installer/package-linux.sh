#!/bin/sh
# Builds a .deb from target/release/gtr. Usage: package-linux.sh <version>
set -eu
v=$1
root=$(mktemp -d)
chmod 755 "$root"
install -Dm755 target/release/gtr "$root/usr/bin/gtr"
install -Dm644 assets/icon-192.png "$root/usr/share/icons/hicolor/192x192/apps/open-gtr.png"
install -Dm644 LICENSE "$root/usr/share/doc/open-gtr/copyright"
# open-sandbox (needs python3 and bubblewrap)
mkdir -p "$root/usr/share/open-gtr/sandbox"
cp -r sandbox/open_sandbox sandbox/open-sandbox sandbox/LICENSE sandbox/README.md sandbox/README.japan.md "$root/usr/share/open-gtr/sandbox/"
mkdir -p "$root/usr/bin" && ln -s ../share/open-gtr/open-sandbox-run "$root/usr/bin/open-sandbox"
printf '#!/bin/sh\nexec /usr/share/open-gtr/sandbox/open-sandbox "$@"\n' > "$root/usr/share/open-gtr/open-sandbox-run" && chmod 755 "$root/usr/share/open-gtr/open-sandbox-run"
mkdir -p "$root/usr/share/applications" "$root/DEBIAN" dist
# gtr makes "models" in its working folder, so start in the home folder.
printf '[Desktop Entry]\nType=Application\nName=open-gtr\nExec=sh -c "cd && exec gtr"\nIcon=open-gtr\nTerminal=true\nCategories=Development;\n' > "$root/usr/share/applications/open-gtr.desktop"
printf 'Package: open-gtr\nVersion: %s\nArchitecture: amd64\nMaintainer: aon-co-jp <norukia.jp@gmail.com>\nDepends: libc6 (>= 2.35)\nDescription: Local AI tools with a web page on this PC\n' "$v" > "$root/DEBIAN/control"
dpkg-deb --build --root-owner-group "$root" "dist/open-gtr-linux-x64.deb"
