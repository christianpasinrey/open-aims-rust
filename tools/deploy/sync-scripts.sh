#!/usr/bin/env bash
# Puts the scripts of source/tools/deploy in /opt/aims, and creates deploy.env if missing. The installers call it.
set -euo pipefail
cd /opt/aims
install -m 644 source/tools/deploy/* .
[ -f deploy.env ] || sed "s|^REPO=.*|REPO=$(git -C source remote get-url origin)|; s|^BRANCH=.*|BRANCH=$(git -C source branch --show-current)|" deploy.env.example > deploy.env
