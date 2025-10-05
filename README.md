## codec_api

Just an API proxy to not expose the rawg.io API key needed for codec.

### Local Development

1. Create a `.env` file with your RAWG API key:

   ```
   RAWG_API_KEY=your_key_here
   ```

2. Install dependencies:

   ```bash
   bun install
   ```

3. Start the local development server:

   ```bash
   bun run dev
   ```

4. Test the API:
   - Search: `http://localhost:3000/api/search?term=mario`
   - Details: `http://localhost:3000/api/details?id=3498`

### Deployment (Vercel)

1. Make sure `RAWG_API_KEY` is set in your Vercel environment variables
2. Push to your repository
3. Vercel will automatically deploy

### API Endpoints

- **GET /api/search?term={search}** - Search for games
- **GET /api/details?id={gameId}** - Get game details
