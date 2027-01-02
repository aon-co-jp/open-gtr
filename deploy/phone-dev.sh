# Termux: Ubuntu (proot, no root) with web development tools. Run it again to retry what failed.
free=$(df -k "$HOME" | awk 'NR==2{print int($4/1048576)}')
[ "$free" -ge 10 ] || { echo "空きが足りません(10GB以上必要、現在 ${free}GB) / need 10GB free"; exit 1; }
termux-wake-lock
pkg update -y && pkg install -y proot-distro llama-cpp git || exit 1
proot-distro login ubuntu -- true 2>/dev/null || proot-distro install ubuntu || exit 1
inner=$(cat <<'IN'
export DEBIAN_FRONTEND=noninteractive PATH="$HOME/.cargo/bin:$PATH"
failed=""
try() { echo "== $1"; shift; "$@" </dev/null || failed="$failed [$*]"; }
try update apt-get update
for p in build-essential git curl pkg-config libssl-dev libyaml-dev gnucobol4 gfortran \
  php-cli php-mbstring php-xml php-curl php-sqlite3 php-zip composer ruby-full \
  python3-venv python3-pip openjdk-21-jdk nodejs npm gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64; do
  try "$p" apt-get install -y "$p"
done
[ -x "$HOME/.cargo/bin/cargo" ] || try rust sh -c 'curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal'
try windows-target rustup target add x86_64-pc-windows-gnu
try rails gem install rails --no-document
try python-venv python3 -m venv "$HOME/web"
try python-web "$HOME/web/bin/pip" install django fastapi "uvicorn[standard]"
try node-tools npm install -g typescript bootstrap create-vite create-expo-app
try laravel composer global require laravel/installer
[ -d "$HOME/RPoem" ] || try RPoem git clone --depth 1 https://github.com/aon-co-jp/RPoem "$HOME/RPoem"
echo; if [ -n "$failed" ]; then echo "失敗 / failed:$failed"; else echo "すべて完了 / all done"; fi
IN
)
proot-distro login ubuntu -- bash -c "$inner" 2>&1 | tee "$HOME/phone-dev.log" | grep -E "^==|完了|failed"
