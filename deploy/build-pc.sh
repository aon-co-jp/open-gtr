#!/bin/sh
# Runs in WSL: builds the Linux binary from a fresh clone and puts it next to this script.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
work=$(mktemp -d)
git clone --depth 1 https://github.com/aon-co-jp/open-gtr "$work/open-gtr"
CARGO_TARGET_DIR="$HOME/.cache/open-gtr-target" cargo build --release --locked --manifest-path "$work/open-gtr/Cargo.toml"
cp "$HOME/.cache/open-gtr-target/release/gtr" "$here/gtr"
cp "$work/open-gtr/deploy/gtr-web.service" "$work/open-gtr/deploy/setup-mail.sh" "$work/open-gtr/deploy/install-vps.sh" "$work/open-gtr/deploy/route.py" "$here/"
echo "built: $here/gtr"
