#!/bin/sh
# Runs on the VPS as root, from the folder that holds the uploaded files. Nothing is built here
# and aruaru-llm is not touched.
set -eu
cd "$(dirname "$0")"
host=open-gtr.com
ip=160.251.237.162
# The certificate can only be issued once the name points here.
getent ahostsv4 "$host" | grep -q "^$ip " || { echo "DNS: set an A record for $host to $ip first (nothing changed) / 先に DNS を設定してください"; exit 1; }
getent ahostsv4 "www.$host" | grep -q "^$ip " || { echo "DNS: set an A record for www.$host to $ip first (nothing changed)"; exit 1; }
command -v certbot >/dev/null || { echo "certbot not found: nothing changed"; exit 1; }
conf=/root/open-web-server/domains.toml
chmod +x gtr
./gtr --help >/dev/null || { echo "gtr does not run on this server"; exit 1; }
[ -f "$conf" ] || { echo "$conf not found: nothing changed"; exit 1; }
systemctl is-active --quiet open-web-server || { echo "open-web-server is not running: nothing changed"; exit 1; }

[ -f /usr/local/bin/gtr ] && cp /usr/local/bin/gtr /usr/local/bin/gtr.prev
install -m 755 gtr /usr/local/bin/gtr
install -m 644 gtr-page.service /etc/systemd/system/gtr-page.service
systemctl daemon-reload
systemctl enable --quiet gtr-page
systemctl restart gtr-page
sleep 3
if ! curl -fsS -o /dev/null http://127.0.0.1:8199/; then
  echo "gtr-page did not answer"; journalctl -u gtr-page -n 20 --no-pager
  if [ -f /usr/local/bin/gtr.prev ]; then cp /usr/local/bin/gtr.prev /usr/local/bin/gtr; systemctl restart gtr-page; fi
  exit 1
fi

backup="$conf.bak-gtr-$(date +%Y%m%d%H%M%S)"
cp -p "$conf" "$backup"
ls -t "$conf".bak-gtr-* | tail -n +4 | xargs -r rm -f --
python3 route.py "$conf"
systemctl restart open-web-server
sleep 5
hook=/etc/letsencrypt/renewal-hooks/deploy/50-open-web-server.sh
if certbot certonly --non-interactive --keep-until-expiring --webroot -w /var/www/acme-webroot -d "$host" -d "www.$host" --expand --deploy-hook "$hook" &&
  curl -fsS -o /dev/null --resolve "$host:443:127.0.0.1" "https://$host/"; then
  echo "OK: https://$host/"
else
  echo "check failed: restoring the old routes / 経路を元に戻します"
  cp -p "$backup" "$conf"
  systemctl restart open-web-server
  exit 1
fi
