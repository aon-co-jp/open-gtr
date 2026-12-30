#!/bin/sh
# Runs on the VPS as root, from the folder that holds the uploaded files. Nothing is built here
# and aruaru-llm is not touched.
set -eu
cd "$(dirname "$0")"
conf=/root/open-web-server/domains.toml
chmod +x gtr
./gtr --help >/dev/null || { echo "gtr does not run on this server"; exit 1; }
[ -f "$conf" ] || { echo "$conf not found: nothing changed"; exit 1; }
systemctl is-active --quiet open-web-server || { echo "open-web-server is not running: nothing changed"; exit 1; }

[ -f /usr/local/bin/gtr ] && cp /usr/local/bin/gtr /usr/local/bin/gtr.prev
install -m 755 gtr /usr/local/bin/gtr
install -m 644 gtr-web.service /etc/systemd/system/gtr-web.service
[ -f /etc/open-gtr.env ] || sh setup-mail.sh
systemctl daemon-reload
systemctl enable --quiet gtr-web
systemctl restart gtr-web
sleep 3
if ! curl -fsS -o /dev/null -H 'Host: easy-web.tokyo' http://127.0.0.1:8199/; then
  echo "gtr-web did not answer"; journalctl -u gtr-web -n 20 --no-pager
  if [ -f /usr/local/bin/gtr.prev ]; then cp /usr/local/bin/gtr.prev /usr/local/bin/gtr; systemctl restart gtr-web; fi
  exit 1
fi

backup="$conf.bak-gtr-$(date +%Y%m%d%H%M%S)"
cp -p "$conf" "$backup"
ls -t "$conf".bak-gtr-* | tail -n +4 | xargs -r rm -f --
python3 route.py "$conf"
systemctl restart open-web-server
sleep 5
if curl -fsS -o /dev/null --resolve easy-web.tokyo:443:127.0.0.1 https://easy-web.tokyo/open-gtr/; then
  echo "OK: https://easy-web.tokyo/open-gtr/"
else
  echo "check failed: restoring the old routes / 経路を元に戻します"
  cp -p "$backup" "$conf"
  systemctl restart open-web-server
  exit 1
fi
