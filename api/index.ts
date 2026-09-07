// This file creates a minimal, secure API proxy that works both locally with Bun
// and in production on Vercel as a serverless function.

import type { VercelRequest, VercelResponse } from "@vercel/node";
import { HowLongToBeatService } from "howlongtobeat-ts";

// create HowLongToBeat service instance
const hltbService = new HowLongToBeatService(0);

const IGDB_GAME_FIELDS = [
  "id",
  "name",
  "slug",
  "url",
  "summary",
  "storyline",
  "first_release_date",
  "aggregated_rating",
  "aggregated_rating_count",
  "total_rating",
  "total_rating_count",
  "rating",
  "rating_count",
  "hypes",
  "follows",
  "category",
  "status",
  "game_type",
  "game_status",
  "version_title",
  "cover.*",
  "artworks.*",
  "screenshots.*",
  "videos.*",
  "websites.*",
  "genres.*",
  "themes.*",
  "game_modes.*",
  "player_perspectives.*",
  "platforms.*",
  "release_dates.*",
  "involved_companies.*",
  "involved_companies.company.*",
  "age_ratings.*",
  "alternative_names.*",
  "external_games.*",
  "game_engines.*",
  "keywords.*",
  "language_supports.*",
  "multiplayer_modes.*",
  "collections.*",
  "collection.*",
  "franchise.*",
  "franchises.*",
  "similar_games.*",
  "parent_game.*",
  "version_parent.*",
  "dlcs.*",
  "expansions.*",
  "bundles.*",
  "remakes.*",
  "remasters.*",
  "ports.*",
  "standalone_expansions.*",
  "expanded_games.*",
  "forks.*",
  "game_localizations.*",
  "tags",
  "checksum",
  "created_at",
  "updated_at",
].join(",");

function escapeIgdbString(value: string) {
  return value.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

function getLimit(value: string | null, fallback = 5) {
  if (!value) {
    return fallback;
  }

  const limit = Number.parseInt(value, 10);
  if (!Number.isFinite(limit)) {
    return fallback;
  }

  return Math.min(Math.max(limit, 1), 50);
}

function isValidIgdbEndpointPath(value: string) {
  return /^[a-z0-9_]+(?:\/count)?$/i.test(value);
}

const IGDB_TOKEN_URL = "https://id.twitch.tv/oauth2/token";
// Twitch tokens live ~60 days. Renew a day early so none expires mid request.
const IGDB_TOKEN_SAFETY_WINDOW_MS = 24 * 60 * 60 * 1000;

let cachedIgdbToken: { accessToken: string; expiresAt: number } | null = null;
let pendingIgdbToken: Promise<string> | null = null;

async function requestIgdbToken(clientId: string, clientSecret: string) {
  const params = new URLSearchParams({
    client_id: clientId,
    client_secret: clientSecret,
    grant_type: "client_credentials",
  });

  const tokenResponse = await fetch(`${IGDB_TOKEN_URL}?${params}`, {
    method: "POST",
  });

  if (!tokenResponse.ok) {
    throw new Error(
      `Twitch token request failed with ${
        tokenResponse.status
      }: ${await tokenResponse.text()}`
    );
  }

  const tokenData = (await tokenResponse.json()) as {
    access_token: string;
    expires_in: number;
  };

  cachedIgdbToken = {
    accessToken: tokenData.access_token,
    expiresAt:
      Date.now() + tokenData.expires_in * 1000 - IGDB_TOKEN_SAFETY_WINDOW_MS,
  };

  console.log(
    `[IGDB] Fetched a new Twitch token, valid for ~${Math.round(
      tokenData.expires_in / 86400
    )} days`
  );

  return tokenData.access_token;
}

async function getIgdbAccessToken(
  clientId: string,
  clientSecret: string,
  forceRefresh = false
) {
  if (forceRefresh) {
    cachedIgdbToken = null;
  }

  if (cachedIgdbToken && cachedIgdbToken.expiresAt > Date.now()) {
    return cachedIgdbToken.accessToken;
  }

  // Concurrent requests on a cold start share one token call instead of racing.
  if (!pendingIgdbToken) {
    pendingIgdbToken = requestIgdbToken(clientId, clientSecret).finally(() => {
      pendingIgdbToken = null;
    });
  }

  return pendingIgdbToken;
}

async function callIgdb(
  endpointPath: string,
  body: string,
  authHeaders: Record<string, string>
) {
  const apiResponse = await fetch(`https://api.igdb.com/v4/${endpointPath}`, {
    method: "POST",
    headers: {
      Accept: "application/json",
      ...authHeaders,
      "Content-Type": "text/plain",
    },
    body,
  });

  const contentType = apiResponse.headers.get("content-type") || "";
  const data = contentType.includes("application/json")
    ? await apiResponse.json()
    : { error: await apiResponse.text() };

  return { status: apiResponse.status, data };
}

async function readRequestBody(req: VercelRequest) {
  if (typeof req.body === "string") {
    return req.body;
  }

  if (Buffer.isBuffer(req.body)) {
    return req.body.toString("utf8");
  }

  if (req.body && typeof req.body === "object") {
    return JSON.stringify(req.body);
  }

  const chunks: Buffer[] = [];
  for await (const chunk of req) {
    chunks.push(typeof chunk === "string" ? Buffer.from(chunk) : chunk);
  }

  return Buffer.concat(chunks).toString("utf8");
}

function getIgdbPostBody(rawBody: string) {
  const trimmedBody = rawBody.trim();
  if (!trimmedBody) {
    return "";
  }

  try {
    const jsonBody = JSON.parse(trimmedBody);
    if (jsonBody && typeof jsonBody.query === "string") {
      return jsonBody.query;
    }
  } catch {
    // Plain APICalypse bodies are expected here, e.g. `fields name; limit 5;`.
  }

  return trimmedBody;
}

async function fetchIgdbEndpoint(endpointPath: string, body: string) {
  const igdbClientId = process.env.IGDB_CLIENT_ID;
  const igdbClientSecret = process.env.IGDB_CLIENT_SECRET;

  if (!igdbClientId || !igdbClientSecret) {
    return {
      status: 500,
      data: {
        error:
          "IGDB_CLIENT_ID and IGDB_CLIENT_SECRET must be configured on the server.",
      },
    };
  }

  let lastResponse: { status: number; data: unknown } | null = null;

  // The second pass only runs when IGDB rejects the cached token,
  // e.g. after the token was revoked before its expiry.
  for (const forceRefresh of [false, true]) {
    let accessToken: string;

    try {
      accessToken = await getIgdbAccessToken(
        igdbClientId,
        igdbClientSecret,
        forceRefresh
      );
    } catch (error) {
      console.error("Error fetching IGDB access token:", error);
      return {
        status: 502,
        data: { error: "Failed to obtain an IGDB access token." },
      };
    }

    const response = await callIgdb(endpointPath, body, {
      "Client-ID": igdbClientId,
      Authorization: `Bearer ${accessToken}`,
    });

    if (response.status !== 401) {
      return response;
    }

    lastResponse = response;
  }

  return lastResponse as { status: number; data: unknown };
}

async function fetchIgdbGames(body: string) {
  return fetchIgdbEndpoint("games", body);
}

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

  // ==================== IGDB API ENDPOINT ====================
  if (pathname.startsWith("/api/igdb/")) {
    const method = (req.method || "GET").toUpperCase();
    const endpointPath = pathname.slice("/api/igdb/".length);

    if (!isValidIgdbEndpointPath(endpointPath)) {
      return res.status(400).json({ error: "Invalid IGDB endpoint." });
    }

    if (method !== "POST") {
      return res.status(405).json({ error: "Method not allowed." });
    }

    try {
      const body = getIgdbPostBody(await readRequestBody(req));
      if (!body) {
        return res.status(400).json({
          error:
            "IGDB query body is required. Send text/plain APICalypse or JSON { query }.",
        });
      }

      console.log(`[IGDB] Proxying custom ${endpointPath} query`);
      const { status, data } = await fetchIgdbEndpoint(endpointPath, body);
      return res.status(status).json(data);
    } catch (error) {
      console.error("Error fetching from IGDB API:", error);
      return res.status(502).json({ error: "Failed to fetch from IGDB API." });
    }
  }

  if (pathname === "/api/igdb") {
    const method = (req.method || "GET").toUpperCase();

    try {
      if (method === "POST") {
        const body = getIgdbPostBody(await readRequestBody(req));
        if (!body) {
          return res.status(400).json({
            error:
              "IGDB query body is required. Send text/plain APICalypse or JSON { query }.",
          });
        }

        console.log("[IGDB] Proxying custom games query");
        const { status, data } = await fetchIgdbGames(body);
        return res.status(status).json(data);
      }

      if (method !== "GET") {
        return res.status(405).json({ error: "Method not allowed." });
      }

      const gameId = searchParams.get("id") || (req.query.id as string);
      const searchTerm =
        searchParams.get("term") ||
        searchParams.get("name") ||
        (req.query.term as string) ||
        (req.query.name as string);
      const limit = getLimit(
        searchParams.get("limit") || (req.query.limit as string)
      );

      let body = "";
      if (gameId) {
        if (!/^\d+$/.test(gameId)) {
          return res.status(400).json({ error: "Game ID must be numeric." });
        }

        const parsedGameId = Number.parseInt(gameId, 10);

        console.log(`[IGDB] Getting details for game ID: ${gameId}`);
        body = `fields ${IGDB_GAME_FIELDS}; where id = ${parsedGameId}; limit 1;`;
      } else if (searchTerm) {
        console.log(`[IGDB] Searching for: ${searchTerm}`);
        body = `search "${escapeIgdbString(
          searchTerm
        )}"; fields ${IGDB_GAME_FIELDS}; limit ${limit};`;
      } else {
        return res
          .status(400)
          .json({ error: "Search term or game ID is required." });
      }

      const { status, data } = await fetchIgdbGames(body);
      return res.status(status).json(data);
    } catch (error) {
      console.error("Error fetching from IGDB API:", error);
      return res.status(502).json({ error: "Failed to fetch from IGDB API." });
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
      igdb: [
        "/api/igdb?term=",
        "/api/igdb?name=",
        "/api/igdb?id=",
        "POST /api/igdb",
        "POST /api/igdb/{endpoint}",
      ],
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
