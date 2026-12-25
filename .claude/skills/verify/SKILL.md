---
name: verify
description: Start the proxy, ask it real questions and compare its answers with the live one. Use it before calling a change done.
---

# Try the proxy

1. Start it: `set -a; . ./.env; set +a; PORT=3000 cargo run`. The README lists the settings. Never print the values.
2. No key for RAWG or SteamGridDB at hand? Add `OLD_PROXY=https://api.codeclibrary.dev`, and the live proxy answers those two.
3. Compare: `python scripts/compare.py http://127.0.0.1:3000`. It asks both the same questions and shows every difference. An answer that changed at the database in between is fine, anything else needs a reason.
4. See what it keeps: `curl http://127.0.0.1:3000/health`.
5. To see it inside Codec, start the app with `CODEC_API=http://127.0.0.1:3000`.
