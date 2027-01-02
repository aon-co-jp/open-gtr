# Termux: Ubuntu (proot, no root needed) with web development tools, and llama.cpp for a coding AI.
# Run: curl -fsSL https://raw.githubusercontent.com/aon-co-jp/open-gtr/main/deploy/dev-phone.sh -o dev.sh && sh dev.sh
# No model is downloaded. Safe to run again.
free=$(df -Pk "$HOME" | awk 'NR==2{print int($4/1048576)}')
[ "$free" -ge 10 ] || { echo "空き容量が ${free}GB です。10GB 以上必要です。"; exit 1; }
termux-wake-lock 2>/dev/null
pkg update -y && pkg install -y proot-distro llama-cpp || { echo "Termux の準備に失敗しました"; exit 1; }
proot-distro login ubuntu -- true 2>/dev/null || proot-distro install ubuntu || exit 1
cat > "$HOME/dev-ubuntu.sh" <<'INNER'
export DEBIAN_FRONTEND=noninteractive COMPOSER_ALLOW_SUPERUSER=1
failed=""
step() { name=$1; shift; echo "=== $name ==="; "$@" || failed="$failed $name"; }
step apt-update apt-get update
step c-cpp apt-get install -y build-essential cmake git curl ca-certificates pkg-config libssl-dev unzip
step windows-cross apt-get install -y mingw-w64
step php apt-get install -y php-cli php-mbstring php-xml php-curl php-zip php-sqlite3 composer
step ruby apt-get install -y ruby-full libyaml-dev libsqlite3-dev zlib1g-dev
step python apt-get install -y python3 python3-venv python3-pip
step java apt-get install -y default-jdk-headless
step node sh -c 'apt-get install -y nodejs npm && npm install -g n && n lts'
hash -r
step typescript npm install -g typescript
step rust sh -c 'curl -fsSL https://sh.rustup.rs | sh -s -- -y && . "$HOME/.cargo/env" && rustup target add x86_64-pc-windows-gnu'
step laravel composer global require laravel/installer
step rails gem install rails --no-document
step python-web sh -c 'python3 -m venv /opt/web && /opt/web/bin/pip install django fastapi "uvicorn[standard]"'
echo
if [ -z "$failed" ]; then echo "すべて入りました"; else echo "失敗:$failed"; fi
for c in gcc php composer ruby python3 java node tsc; do printf '%s: ' "$c"; command -v "$c" >/dev/null && echo ok || echo NG; done
INNER
proot-distro login ubuntu -- bash -s < "$HOME/dev-ubuntu.sh" 2>&1 | tee "$HOME/dev-install.log"
echo "Ubuntu を開く: proot-distro login ubuntu"
