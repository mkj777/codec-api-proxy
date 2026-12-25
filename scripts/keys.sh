#!/usr/bin/env bash
# Asks for the keys of RAWG and SteamGridDB and starts the server with those that work.
# It runs on the server, so that the keys go nowhere else: ssh -t <server> bash /opt/codec-api/keys.sh
set -euo pipefail
cd "$(dirname "$0")"

take() {
  local name=$1 question=$2 key status
  read -rsp "$name (Enter leaves it as it is): " key
  echo
  [ -n "$key" ] || return 0
  # From standard input, or the key would show in the list of processes.
  status=$(printf "$question" "$key" | curl --silent --output /dev/null --write-out '%{http_code}' --max-time 20 --config -) || true
  if [ "$status" != 200 ]; then
    echo "  Not accepted (answer $status). Nothing was changed."
    return 0
  fi
  sed -i "/^$name=/d" keys.env
  echo "$name=$key" >> keys.env
  echo "  It works."
}

take RAWG_API_KEY 'url = "https://api.rawg.io/api/games?page_size=1&key=%s"\n'
take STEAMGRID_API_KEY 'url = "https://www.steamgriddb.com/api/v2/search/autocomplete/Hades"\nheader = "Authorization: Bearer %s"\n'
docker compose up --detach --wait
for name in RAWG_API_KEY STEAMGRID_API_KEY; do
  grep -q "^$name=." keys.env && echo "$name is there." || echo "$name is still missing."
done
