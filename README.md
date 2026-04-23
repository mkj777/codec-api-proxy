## codec_api_proxy

api proxy to not expose the RAWG.io and SteamGridDB API keys needed for codec library deployed with vercel
also has endpoints for fetching IGDB and HowLongToBeat.com

### API Endpoints

#### RAWG API

- **GET /api/rawg/search?term={gameName}** - Search for games
- **GET /api/rawg/details?id={gameId}** - Get game details

#### IGDB API

- **GET /api/igdb?term={gameName}** - Search for games with rich IGDB metadata
- **GET /api/igdb?name={gameName}** - Search alias for term
- **GET /api/igdb?id={gameId}** - Get rich IGDB game details by ID
- **POST /api/igdb** - Proxy a custom IGDB games query. Send `text/plain` APICalypse or JSON `{ "query": "fields name; limit 5;" }`
- **POST /api/igdb/{endpoint}** - Proxy a custom IGDB query to another endpoint, for example `/api/igdb/external_games`

#### SteamGridDB API

- **GET /api/griddb/search?term={search}** - Search for games
- **GET /api/griddb/game?id={gameId}** - Get game info
- **GET /api/griddb/grids?id={gameId}** - Get grid images (600x900px covers)
- **GET /api/griddb/heroes?id={gameId}** - Get hero images (1920x620px banners)
- **GET /api/griddb/logos?id={gameId}** - Get logo images (transparent PNGs)
- **GET /api/griddb/icons?id={gameId}** - Get icon images (square icons)

#### HowLongToBeat.com API

- **GET /api/hltb/search?term={gameName}** - Search for games
