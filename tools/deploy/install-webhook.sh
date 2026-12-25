#!/usr/bin/env bash
# Publishes AIMS on each push: installs the receiver of GitHub's webhook. Run install.sh first.
# It can be repeated, also to bring newer scripts: it keeps the keys that already exist.
set -euo pipefail
[ "$(id -u)" = 0 ] || { echo "Run it as root." >&2; exit 1; }
cd /opt/aims
[ -f .env.docker ] || { echo "Install AIMS first: install.sh" >&2; exit 1; }
bash source/tools/deploy/sync-scripts.sh
. ./deploy.env
apt-get install -y -qq webhook git > /dev/null

# GitHub's host keys, from its own API over HTTPS and not from the first connection.
curl -fsS https://api.github.com/meta | python3 -c 'import json,sys; [print("github.com", k) for k in json.load(sys.stdin)["ssh_keys"]]' > github_known_hosts
mkdir -p -m 700 /root/.ssh
[ -f /root/.ssh/aims_deploy ] || ssh-keygen -q -t ed25519 -N '' -C "aims-deploy" -f /root/.ssh/aims_deploy

id aims-webhook > /dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin aims-webhook
if [ -f hooks.json ]; then secret=$(bash ./webhook-secret.sh); else secret=$(openssl rand -hex 32); fi
# Through stdin: arguments are visible to every user of the server.
( umask 077; sed -f /dev/stdin hooks.example.json > hooks.json <<< "s|SECRET|$secret|; s|BRANCH|$BRANCH|" )
chown root:aims-webhook hooks.json
chmod 640 hooks.json

install -m 644 aims-webhook.service aims-update.service aims-update.path /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now aims-webhook.service aims-update.path
systemctl restart aims-webhook.service
sleep 1
systemctl is-active aims-webhook.service aims-update.path
# A well signed notice of another branch: it must recognise it and do nothing.
body='{"ref":"refs/heads/-none-"}'
signature=$(python3 -c 'import hashlib, hmac, sys; key, body = sys.stdin.read().splitlines(); print(hmac.new(key.encode(), body.encode(), hashlib.sha256).hexdigest())' <<< "$secret"$'\n'"$body")
curl -s -H 'Content-Type: application/json' -H "X-Hub-Signature-256: sha256=$signature" -d "$body" http://127.0.0.1:9811/hooks/aims | grep -q 'not satisfied' ||
  { echo "The webhook receiver does not answer well: journalctl -u aims-webhook" >&2; exit 1; }

page=$(sed -E 's#^(git@github\.com:|https://github\.com/)#https://github.com/#; s#\.git$##' <<< "$REPO")
echo
echo "INSTALLED. It will publish the branch $BRANCH of $REPO. Still to do:"
echo "  1. In the proxy, send /_deploy to http://127.0.0.1:9811/hooks/aims (see nginx.conf.example)"
echo "  2. The webhook, in $page/settings/hooks/new"
echo "       Payload URL:  $(sed -n 's/^APP_URL=//p' .env.docker)/_deploy"
echo "       Content type: application/json"
echo "       Events:       Just the push event"
echo "       Secret:       printed by  bash /opt/aims/webhook-secret.sh"
case $REPO in git@*)
  echo "  3. The deploy key, without write access, in $page/settings/keys/new"
  echo "       $(cat /root/.ssh/aims_deploy.pub)" ;;
esac
