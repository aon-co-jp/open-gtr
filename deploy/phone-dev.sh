# Termux: make this phone a small development machine (Ubuntu, build tools, coding LLM).
# Run: curl -fsSLO https://raw.githubusercontent.com/aon-co-jp/open-gtr/main/deploy/phone-dev.sh && sh phone-dev.sh
# It does not run Windows. It can only cross-build Windows .exe files (test them on a PC).
set -e
g=$HOME/gtr
model=qwen2.5-coder-1.5b-instruct-q4_k_m.gguf
url=https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/main/$model
free=$(df -Pk "$HOME" | awk 'NR==2{print int($4/1048576)}')
[ "$free" -ge 5 ] || { echo "空きが ${free}GB です。5GB 以上必要です。/ Need 5GB free."; exit 1; }
termux-wake-lock || true
echo "== 1/3 Termux packages =="
pkg update -y
pkg install -y proot-distro llama-cpp git curl
echo "== 2/3 Ubuntu (Linux) =="
proot-distro login ubuntu -- true 2>/dev/null || proot-distro install ubuntu
proot-distro login ubuntu -- sh -c 'apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y build-essential git curl python3 python3-venv nodejs npm rustc cargo gcc-mingw-w64-x86-64'
echo "== 3/3 coding LLM =="
mkdir -p "$g"
# Reuse a model already on the phone instead of downloading it again.
d=$HOME/storage/downloads/gtr
found=$(find "$g" "$d" -maxdepth 1 -iname "$model" -size +500M 2>/dev/null | head -n 1)
[ -z "$found" ] || [ "$found" = "$g/$model" ] || cp "$found" "$g/$model"
if [ ! -s "$g/$model" ]; then
  printf '%s を huggingface.co (Qwen 公式, 約1.1GB, Apache-2.0) からダウンロードしますか? [y/N] ' "$model"
  read -r yes
  if [ "$yes" = y ]; then curl -fL -C - -o "$g/$model.part" "$url" && mv "$g/$model.part" "$g/$model"; fi
fi
cat > "$PREFIX/bin/ubuntu" <<'E'
#!/bin/sh
exec proot-distro login ubuntu "$@"
E
cat > "$PREFIX/bin/ai" <<E
#!/bin/sh
# Chat with the coding LLM on this phone only: open http://127.0.0.1:8083 in the browser.
termux-wake-lock
exec llama-server -m "$g/$model" --host 127.0.0.1 --port 8083 -t 4 -c 4096
E
chmod +x "$PREFIX/bin/ubuntu" "$PREFIX/bin/ai"
echo "完了 / Done.  Linux: ubuntu    AI: ai  ->  http://127.0.0.1:8083"
[ -s "$g/$model" ] || echo "AI のモデルは未取得です。/ The model was not downloaded."
