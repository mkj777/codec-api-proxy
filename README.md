## codec_api_proxy

api proxy to not expose the RAWG.io and SteamGridDB API keys needed for codec library deployed with vercel
also has an endpoint for fetching HowLongToBeat.com

### API Endpoints

#### RAWG API

- **GET /api/rawg/search?term={gameName}** - Search for games
- **GET /api/rawg/details?id={gameId}** - Get game details

#### SteamGridDB API

- **GET /api/griddb/search?term={search}** - Search for games
- **GET /api/griddb/game?id={gameId}** - Get game info
- **GET /api/griddb/grids?id={gameId}** - Get grid images (600x900px covers)
- **GET /api/griddb/heroes?id={gameId}** - Get hero images (1920x620px banners)
- **GET /api/griddb/logos?id={gameId}** - Get logo images (transparent PNGs)
- **GET /api/griddb/icons?id={gameId}** - Get icon images (square icons)

#### HowLongToBeat.com API

- **GET /api/hltb/search?term={gameName}** - Search for games
