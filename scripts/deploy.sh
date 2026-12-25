#!/usr/bin/env bash
# Builds the image here and starts it on the server, which needs neither a compiler nor the code.
# The keys stay on the server, in /opt/codec-api/keys.env.
set -euo pipefail
cd "$(dirname "$0")/.."

server=${1:-vps}
if [ -n "$(git status --porcelain)" ]; then
  echo "Commit your changes first, so that the running version has a name."
  exit 1
fi
version=$(git rev-parse --short=12 HEAD)

docker build --quiet --platform linux/amd64 --build-arg SOURCE_COMMIT="$version" --tag "codec-api:$version" .
docker save "codec-api:$version" | gzip | ssh "$server" "gunzip | docker load"
scp -q compose.yml scripts/keys.sh "$server:/opt/codec-api/"
ssh "$server" "
  set -e
  cd /opt/codec-api
  echo VERSION=$version > .env
  docker compose up --detach --wait
  docker image ls codec-api --format '{{.Tag}}' | tail -n +4 | sed 's/^/codec-api:/' | xargs -r docker image rm
  docker exec codec-api /codec-api --check && echo 'Version $version is running.'
"
