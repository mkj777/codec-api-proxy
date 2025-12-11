// This file creates a minimal, secure API proxy that works both locally with Bun
// and in production on Vercel as a serverless function.

import type { VercelRequest, VercelResponse } from "@vercel/node";
import { HowLongToBeatService } from "howlongtobeat-ts";

// create HowLongToBeat service instance
const hltbService = new HowLongToBeatService(0);

// Main handler function for Vercel
export default async function handler(req: VercelRequest, res: VercelResponse) {
  // Get the path from the request
  const { pathname, searchParams } = new URL(
    req.url!,
    `http://${req.headers.host}`
  );

  // ==================== RAWG API ENDPOINTS ====================
  if (pathname === "/api/rawg/search") {
    const rawgApiKey = process.env.RAWG_API_KEY;
    if (!rawgApiKey) {
      return res.status(500).json({
        error: "RAWG_API_KEY not configured on the server.",
      });
    }

    const searchTerm = searchParams.get("term") || (req.query.term as string);
    if (!searchTerm) {
      return res.status(400).json({ error: "Search term is required." });
    }

    try {
      console.log(`[RAWG] Searching for: ${searchTerm}`);
      const rawgApiUrl = `https://api.rawg.io/api/games?key=${rawgApiKey}&search=${searchTerm}&page_size=5`;
      const apiResponse = await fetch(rawgApiUrl);
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from RAWG API:", error);
      return res.status(502).json({ error: "Failed to fetch from RAWG API." });
    }
  }

  if (pathname === "/api/rawg/details") {
    const rawgApiKey = process.env.RAWG_API_KEY;
    if (!rawgApiKey) {
      return res.status(500).json({
        error: "RAWG_API_KEY not configured on the server.",
      });
    }

    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }

    try {
      console.log(`[RAWG] Getting details for game ID: ${gameId}`);
      const rawgApiUrl = `https://api.rawg.io/api/games/${gameId}?key=${rawgApiKey}`;
      const apiResponse = await fetch(rawgApiUrl);
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from RAWG API:", error);
      return res.status(502).json({ error: "Failed to fetch from RAWG API." });
    }
  }

  // ==================== STEAMGRIDDB API ENDPOINTS ====================
  if (pathname === "/api/griddb/search") {
    const steamGridApiKey = process.env.STEAMGRID_API_KEY;
    if (!steamGridApiKey) {
      return res.status(500).json({
        error: "STEAMGRID_API_KEY not configured on the server.",
      });
    }

    const searchTerm = searchParams.get("term") || (req.query.term as string);
    if (!searchTerm) {
      return res.status(400).json({ error: "Search term is required." });
    }

    try {
      console.log(`[SteamGridDB] Searching for: ${searchTerm}`);
      const steamGridUrl = `https://www.steamgriddb.com/api/v2/search/autocomplete/${encodeURIComponent(
        searchTerm
      )}`;
      const apiResponse = await fetch(steamGridUrl, {
        headers: {
          Authorization: `Bearer ${steamGridApiKey}`,
        },
      });
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from SteamGridDB API:", error);
      return res
        .status(502)
        .json({ error: "Failed to fetch from SteamGridDB API." });
    }
  }

  if (pathname === "/api/griddb/game") {
    const steamGridApiKey = process.env.STEAMGRID_API_KEY;
    if (!steamGridApiKey) {
      return res.status(500).json({
        error: "STEAMGRID_API_KEY not configured on the server.",
      });
    }

    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }

    try {
      console.log(`[SteamGridDB] Getting game info for ID: ${gameId}`);
      const steamGridUrl = `https://www.steamgriddb.com/api/v2/games/id/${gameId}`;
      const apiResponse = await fetch(steamGridUrl, {
        headers: {
          Authorization: `Bearer ${steamGridApiKey}`,
        },
      });
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from SteamGridDB API:", error);
      return res
        .status(502)
        .json({ error: "Failed to fetch from SteamGridDB API." });
    }
  }

  if (pathname === "/api/griddb/grids") {
    const steamGridApiKey = process.env.STEAMGRID_API_KEY;
    if (!steamGridApiKey) {
      return res.status(500).json({
        error: "STEAMGRID_API_KEY not configured on the server.",
      });
    }

    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }

    try {
      console.log(`[SteamGridDB] Getting grids for game ID: ${gameId}`);
      const steamGridUrl = `https://www.steamgriddb.com/api/v2/grids/game/${gameId}`;
      const apiResponse = await fetch(steamGridUrl, {
        headers: {
          Authorization: `Bearer ${steamGridApiKey}`,
        },
      });
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from SteamGridDB API:", error);
      return res
        .status(502)
        .json({ error: "Failed to fetch from SteamGridDB API." });
    }
  }

  if (pathname === "/api/griddb/heroes") {
    const steamGridApiKey = process.env.STEAMGRID_API_KEY;
    if (!steamGridApiKey) {
      return res.status(500).json({
        error: "STEAMGRID_API_KEY not configured on the server.",
      });
    }

    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }

    try {
      console.log(`[SteamGridDB] Getting heroes for game ID: ${gameId}`);
      const steamGridUrl = `https://www.steamgriddb.com/api/v2/heroes/game/${gameId}`;
      const apiResponse = await fetch(steamGridUrl, {
        headers: {
          Authorization: `Bearer ${steamGridApiKey}`,
        },
      });
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from SteamGridDB API:", error);
      return res
        .status(502)
        .json({ error: "Failed to fetch from SteamGridDB API." });
    }
  }

  if (pathname === "/api/griddb/logos") {
    const steamGridApiKey = process.env.STEAMGRID_API_KEY;
    if (!steamGridApiKey) {
      return res.status(500).json({
        error: "STEAMGRID_API_KEY not configured on the server.",
      });
    }

    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }

    try {
      console.log(`[SteamGridDB] Getting logos for game ID: ${gameId}`);
      const steamGridUrl = `https://www.steamgriddb.com/api/v2/logos/game/${gameId}`;
      const apiResponse = await fetch(steamGridUrl, {
        headers: {
          Authorization: `Bearer ${steamGridApiKey}`,
        },
      });
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from SteamGridDB API:", error);
      return res
        .status(502)
        .json({ error: "Failed to fetch from SteamGridDB API." });
    }
  }

  if (pathname === "/api/griddb/icons") {
    const steamGridApiKey = process.env.STEAMGRID_API_KEY;
    if (!steamGridApiKey) {
      return res.status(500).json({
        error: "STEAMGRID_API_KEY not configured on the server.",
      });
    }

    const gameId = searchParams.get("id") || (req.query.id as string);
    if (!gameId) {
      return res.status(400).json({ error: "Game ID is required." });
    }

    try {
      console.log(`[SteamGridDB] Getting icons for game ID: ${gameId}`);
      const steamGridUrl = `https://www.steamgriddb.com/api/v2/icons/game/${gameId}`;
      const apiResponse = await fetch(steamGridUrl, {
        headers: {
          Authorization: `Bearer ${steamGridApiKey}`,
        },
      });
      const data = await apiResponse.json();
      return res.status(apiResponse.status).json(data);
    } catch (error) {
      console.error("Error fetching from SteamGridDB API:", error);
      return res
        .status(502)
        .json({ error: "Failed to fetch from SteamGridDB API." });
    }
  }

  // ==================== HOWLONGTOBEAT API ENDPOINTS ====================
  if (pathname === "/api/hltb/search") {
    const searchTerm = searchParams.get("term") || (req.query.term as string);
    if (!searchTerm) {
      return res.status(400).json({ error: "Search term is required." });
    }

    try {
      console.log(`[HowLongToBeat] Searching for: ${searchTerm}`);
      const result = await hltbService.search(searchTerm);
      return res.status(200).json({
        success: true,
        results: result,
        count: result.length,
      });
    } catch (error) {
      console.error("Error fetching from HowLongToBeat:", error);
      return res.status(502).json({
        error: "Failed to fetch from HowLongToBeat.",
        details: error instanceof Error ? error.message : "Unknown error",
      });
    }
  }

  // ==================== NOT FOUND ====================
  return res.status(404).json({
    error: "Endpoint not found",
    availableEndpoints: {
      rawg: ["/api/rawg/search?term=", "/api/rawg/details?id="],
      steamgriddb: [
        "/api/griddb/search?term=",
        "/api/griddb/game?id=",
        "/api/griddb/grids?id=",
        "/api/griddb/heroes?id=",
        "/api/griddb/logos?id=",
        "/api/griddb/icons?id=",
      ],
      hltb: ["/api/hltb/search?term="],
    },
  });
}
