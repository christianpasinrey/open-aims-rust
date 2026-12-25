#!/usr/bin/env bash
# Builds the image of what is in source/, with limited memory. Usage: bash build.sh VERSION
set -euo pipefail
cd "$(dirname "$0")"
version=${1:?The version name is missing}
docker buildx version > /dev/null 2>&1 || { echo "Docker's buildx plugin is missing (package docker-buildx-plugin)." >&2; exit 1; }

# Building needs a little over 3.5 GB. With swap and a limit, running short fails the build and not the rest of the server.
SWAP=${SWAP:-/swapfile-aims}
if [ -z "$(swapon --show --noheadings)" ]; then
  ( umask 077; fallocate -l 4G "$SWAP" ); mkswap -q "$SWAP"; swapon "$SWAP"
  grep -qF "$SWAP " /etc/fstab || echo "$SWAP none swap sw 0 0" >> /etc/fstab
fi
docker buildx inspect aims > /dev/null 2>&1 || docker buildx create --name aims --driver docker-container \
  --driver-opt memory=3500m --driver-opt memory-swap=7500m --driver-opt cpu-period=100000 --driver-opt cpu-quota=300000 > /dev/null

docker buildx build --builder aims --load --progress=plain --build-arg "APP_VERSION=$version" \
  --build-arg "APP_VERSION_DATE=$(git -C source log -1 --format=%cs)" --build-arg BUILD_JOBS=2 -t "open-aims-rust:$version" source
