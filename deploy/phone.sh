# Termux phone node: serve Qwen3.5 2B (used when its file is there, for quicker answers) or 4B, or Qwen2.5 1.5B/0.5B if that is too slow (all Apache-2.0) and keep the VPS tunnel up.
# Install once: sh phone.sh install   (host, port, key and known_hosts come from the earlier setup)
# An Android shell opened without Termux's PATH cannot find ssh or llama-server.
export PREFIX="${PREFIX:-/data/data/com.termux/files/usr}"
case ":$PATH:" in *":$PREFIX/bin:"*) ;; *) export PATH="$PREFIX/bin:$PATH";; esac
g=$HOME/gtr
if [ "${1:-}" = install ]; then
  pkill -f "gtr/run.sh"; pkill -f "127.0.0.1:4602"; pkill -f "llama-server.*8082"
  cp "$0" "$g/run.sh" || exit 1
  rm -f "$g/status.txt"
  nohup sh "$g/run.sh" >/dev/null 2>&1 &
  echo "starting (a few minutes)..."
  for i in $(seq 1 90); do sleep 5; grep -q tunnel "$g/status.txt" 2>/dev/null && break; done
  cat "$g/status.txt"
  exit 0
fi
d=$HOME/storage/downloads/gtr
termux-wake-lock
# Q4_0 runs faster on ARM CPUs with dotprod, so it wins when it is there.
model() { if [ "$1" = 2B ]; then echo "Qwen3.5-2B-Q4_0.gguf"; elif [ "$1" = 4B ] && [ -s "$g/Qwen3.5-4B-Q4_0.gguf" ]; then echo "Qwen3.5-4B-Q4_0.gguf"; elif [ "$1" = 4B ]; then echo "Qwen3.5-4B-Q4_K_M.gguf"; else echo "Qwen2.5-$1-Instruct-Q4_K_M.gguf"; fi; }
gb=$(awk '/^MemTotal/{print int($2/1048576)}' /proc/meminfo)
if [ "$gb" -ge 10 ]; then want="2B 4B 1.5B 0.5B"; elif [ "$gb" -ge 6 ]; then want="1.5B 0.5B"; else want="0.5B"; fi
have=""
for s in $want; do m=$(model $s); if [ -s "$g/$m" ] || [ -s "$d/$m" ]; then have="$have $s"; fi; done
set -- $have
[ $# -gt 0 ] || { echo "tunnel none: no model file for ${gb}GB RAM" > "$g/status.txt"; exit 1; }
start() {
  m=$(model "$1")
  [ -s "$g/$m" ] || { cp "$d/$m" "$g/$m.part" && mv "$g/$m.part" "$g/$m"; } || return 1
  pkill -f "llama-server.*8082"; sleep 1
  # Qwen3.5: no thinking, or the short public answers are used up before the reply.
  kw='{}'; case "$1" in 2B|4B) false;; *) true;; esac || kw='{"enable_thinking":false}'
  nohup llama-server -m "$g/$m" --host 127.0.0.1 --port 8082 -t 4 -c 4096 --chat-template-kwargs "$kw" > "$g/server.log" 2>&1 &
  for i in $(seq 1 60); do curl -sf -m 3 http://127.0.0.1:8082/health >/dev/null && return 0; sleep 3; done
  return 1
}
speed() { curl -s -m 200 -H 'content-type: application/json' -d '{"prompt":"Hello, my name is","n_predict":48}' http://127.0.0.1:8082/completion | sed -n 's/.*"predicted_per_second":\([0-9]*\).*/\1/p'; }
while :; do
  v=0; start "$1" && v=$(speed)
  if [ "${v:-0}" -ge 4 ] || [ $# -eq 1 ]; then break; fi
  shift
done
size=$1
# vps.txt is written on Windows: drop the CR, then rebuild known_hosts from the same values.
hp=$(tr -d '\r' < "$d/vps.txt"); host=${hp%% *}; port=${hp##* }
name=$host; [ "$port" = 22 ] || name="[$host]:$port"
echo "$name $(tr -d '\r' < "$d/hostkey.pub")" > "$g/known_hosts"
: > "$g/ssh.log"
while :; do
  curl -sf -m 5 http://127.0.0.1:8082/health >/dev/null || start "$size"
  ssh -N -i "$HOME/.ssh/gtr_ed25519" -o BatchMode=yes -o UserKnownHostsFile="$g/known_hosts" -o StrictHostKeyChecking=yes -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -p "$port" -R 127.0.0.1:4602:127.0.0.1:8082 "gtrphone@$host" 2>> "$g/ssh.log" &
  pid=$!
  sleep 15
  while :; do
    t=down; kill -0 $pid 2>/dev/null && t=up
    h=ng; curl -sf -m 5 http://127.0.0.1:8082/health >/dev/null && h=ok
    { date; echo "RAM ${gb}GB model $size speed ${v:-0} tok/s server $h tunnel $t"; tail -n 3 "$g/ssh.log"; } > "$g/status.txt"
    [ $t = up ] || break
    [ $h = ok ] || start "$size"
    sleep 60
  done
  tail -n 20 "$g/ssh.log" > "$g/ssh.tmp"; mv "$g/ssh.tmp" "$g/ssh.log"
  sleep 30
done
