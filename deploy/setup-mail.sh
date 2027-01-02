#!/bin/sh
# Writes /etc/open-gtr.env on the server. The mail password is typed here and not shown.
# Gmail: make an "app password" (needs 2-step verification) and spaces are removed for you.
set -eu
[ "$(id -u)" = 0 ] || { echo "run with sudo / sudo で実行してください"; exit 1; }
printf 'login and sender address / ログインと送信に使うアドレス: '; read -r mail
case "$mail" in *@*.*) ;; *) echo "bad address"; exit 1 ;; esac
printf 'app password / アプリパスワード: '
stty -echo; trap 'stty echo' EXIT INT TERM
read -r pass
stty echo; echo
# Gmail shows the app password in groups: drop the spaces (ASCII and others).
pass=$(printf '%s' "$pass" | LC_ALL=C tr -cd '!-~')
case "$pass" in ''|*[!A-Za-z0-9]*) echo "letters and digits only / 英数字だけ(空白なし)"; exit 1 ;; esac
user=$(printf '%s' "$mail" | sed 's/@/%40/')
umask 077
cat > /etc/open-gtr.env <<END
GTR_PUBLIC_HOSTS=open-gtr.com,www.open-gtr.com
GTR_LOGIN_EMAILS=$mail
GTR_MAIL_FROM=$mail
GTR_SMTP_URL=smtps://$user:$pass@smtp.gmail.com
END
echo 'API keys: Enter to skip / 使わないものは Enter'
for name in ANTHROPIC_API_KEY GEMINI_API_KEY DEEPSEEK_API_KEY; do
  printf '%s: ' "$name"
  stty -echo
  read -r key
  stty echo; echo
  case "$key" in *[!A-Za-z0-9_.-]*) echo "bad key, not saved / 保存しません"; key= ;; esac
  [ -z "$key" ] || printf '%s=%s\n' "$name" "$key" >> /etc/open-gtr.env
done
echo 'GTR_CLOUD_DAILY_USD=2' >> /etc/open-gtr.env
echo "wrote /etc/open-gtr.env"
