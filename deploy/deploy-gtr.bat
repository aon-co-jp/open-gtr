@echo off
rem Build open-gtr on this PC (WSL), send it to the VPS and start it.
cd /d "%~dp0"
wsl -d Ubuntu-24.04 --cd "%~dp0." -- sh build-pc.sh || goto :fail
ssh conoha "mkdir -p /root/gtr-deploy" || goto :fail
scp gtr gtr-web.service setup-mail.sh install-vps.sh route.py conoha:/root/gtr-deploy/ || goto :fail
ssh -t conoha "sh /root/gtr-deploy/install-vps.sh" || goto :fail
echo Done.
pause
exit /b 0
:fail
echo FAILED. See the messages above.
pause
exit /b 1
