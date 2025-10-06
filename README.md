## codec_api

api proxy to not expose the RAWG.io and SteamGridDB API keys needed for codec library deployed with vercel

### API Endpoints

#### RAWG API

- **GET /api/search?term={search}** - Search for games
- **GET /api/details?id={gameId}** - Get game details

#### SteamGridDB API

- **GET /api/grid/search?term={search}** - Search for games
- **GET /api/grid/game?id={gameId}** - Get game info
- **GET /api/grid/grids?id={gameId}** - Get grid images (600x900px covers)
- **GET /api/grid/heroes?id={gameId}** - Get hero images (1920x620px banners)
- **GET /api/grid/logos?id={gameId}** - Get logo images (transparent PNGs)
- **GET /api/grid/icons?id={gameId}** - Get icon images (square icons)
