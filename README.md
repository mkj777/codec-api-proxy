# codec-api-proxy

The server behind [Codec](https://github.com/mkj777/codec). It asks the game databases for Codec, so that no key ever has to sit on a player's PC, and it remembers the answers, so that the next player gets them at once.

It runs at `https://api.codeclibrary.dev`.

## What it answers

| Address | Answer |
| --- | --- |
| `GET /api/rawg/search?term=` | RAWG: games with this name |
| `GET /api/rawg/details?id=` | RAWG: everything about one game |
| `GET /api/igdb?term=` or `?id=` | IGDB: games with this name, or one game (`limit` up to 50) |
| `POST /api/igdb/{endpoint}` | IGDB: your own [Apicalypse](https://api-docs.igdb.com/#apicalypse) question, for example to `multiquery` |
| `GET /api/griddb/search?term=` | SteamGridDB: games with this name |
| `GET /api/griddb/game?id=` | SteamGridDB: one game |
| `GET /api/griddb/grids?id=` | SteamGridDB: covers. Also `heroes`, `logos` and `icons` |
| `GET /api/hltb/search?term=` | HowLongToBeat: how long a game takes, in seconds |
| `GET /api/art` | Official art for games that no database covers well |
| `GET /health` | How long it has been running and how much it remembers |

The same question is asked once, even when many ask at the same time. Answers are kept for hours or days, in memory only, and an old answer still helps while a database is down. Nobody's questions are written down.

HowLongToBeat takes 60 questions a minute, from all players together. Whoever comes too late gets a 503, and the server asks for them as soon as there is room, so the answer is there the next time.

To add art, put the pictures into a new folder in `art/` and add a line to `src/art.rs`. Codec finds them without an update.

## Settings

| Variable | Meaning |
| --- | --- |
| `RAWG_API_KEY` | Key for [RAWG](https://rawg.io/apidocs) |
| `STEAMGRID_API_KEY` | Key for [SteamGridDB](https://www.steamgriddb.com/profile/preferences/api) |
| `IGDB_CLIENT_ID`, `IGDB_CLIENT_SECRET` | Twitch app for [IGDB](https://api-docs.igdb.com/#getting-started) |
| `PORT` | 3000 if not set |
| `CACHE_MB` | Memory for answers, 24 if not set |
| `OLD_PROXY` | A proxy to ask while the key for RAWG or SteamGridDB is missing here |

## Development

You need a current [Rust](https://rustup.rs), and Docker for the image.

```
cargo run
scripts/check.sh
```

## Deployment

```
scripts/deploy.sh
```

builds the image here, sends it to the server over SSH and starts it behind Coolify's front door (`compose.yml`). The keys are only on the server, in `/opt/codec-api/keys.env`.

```
ssh -t root@vps bash /opt/codec-api/keys.sh
```

asks for the keys of RAWG and SteamGridDB, tries them and starts the server with those that work.

`codec-api-proxy.vercel.app`, the address in Codec 0.8.0 and older, only passes everything on to it (`vercel.json`).

## License

[MIT](LICENSE)
