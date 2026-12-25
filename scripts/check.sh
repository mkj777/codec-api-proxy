#!/usr/bin/env bash
# Checks and tests everything, or only the parts named: check.sh code image. CI calls the same script.
set -euo pipefail
cd "$(dirname "$0")/.."

code() {
  cargo fmt --check
  cargo clippy --locked --quiet --all-targets -- -D warnings
  cargo test --locked --quiet
}

image() {
  docker build --quiet --tag codec-api:check .
  local name="codec-api-check-$$"
  docker run --rm --detach --read-only --memory 64m --name "$name" codec-api:check >/dev/null
  trap "docker stop $name >/dev/null" EXIT
  for _ in {1..30}; do
    [ "$(docker inspect --format '{{.State.Health.Status}}' "$name")" = healthy ] && break
    sleep 0.5
  done
  docker exec "$name" /codec-api --check
}

[ $# -gt 0 ] || set -- code image
for part in "$@"; do
  echo "== $part"
  "$part"
done
echo "All checks passed."
