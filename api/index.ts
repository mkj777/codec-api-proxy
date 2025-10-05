// This file creates a minimal, secure API proxy that works both locally with Bun
// and in production on Vercel as a serverless function.

import type { VercelRequest, VercelResponse } from "@vercel/node";

// Main handler function for Vercel
export default async function handler(req: VercelRequest, res: VercelResponse) {
  // SECURITY: The API key is automatically loaded from environment variables
  const apiKey = process.env.RAWG_API_KEY;

  if (!apiKey) {
    return res.status(500).json({
      error:
        "API Key not configured on the server. Make sure to set RAWG_API_KEY environment variable.",
    });
  }

  // Get the path from the request
  const { pathname, searchParams } = new URL(
    req.url!,
    `http://${req.headers.host}`
  );

  let rawgApiUrl = "";

  // Router: Check which endpoint is being requested
  if (pathname === "/api/search" || pathname === "/api") {
    const searchTerm = searchParams.get("term") || (req.query.term as string);
    if (!searchTerm) {
      return res.status(400).json({ error: "Search term is required." });
    }
    rawgApiUrl = `https://api.rawg.io/api/games?key=${apiKey}&search=${searchTerm}&page_size=5`;
  } else if (pathname === "/api/details") {
    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }
    rawgApiUrl = `https://api.rawg.io/api/games/${gameId}?key=${apiKey}`;
  } else {
    return res.status(404).json({ error: "Not Found" });
  }

  try {
    console.log(`Forwarding request to RAWG API: ${pathname}`);
    const apiResponse = await fetch(rawgApiUrl);

    // Handle decompression by parsing JSON
    const data = await apiResponse.json();

    // Send clean JSON response
    return res.status(apiResponse.status).json(data);
  } catch (error) {
    console.error("Error fetching from RAWG API:", error);
    return res.status(502).json({ error: "Failed to fetch from RAWG API." });
  }
}
