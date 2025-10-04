// This file creates a minimal, secure API proxy using Bun's native server.
console.log("Bun API Proxy starting...");

Bun.serve({
  port: 3000,

  async fetch(request) {
    const url = new URL(request.url);

    // SECURITY: The API key is automatically loaded by Bun from the .env file.
    const apiKey = process.env.RAWG_API_KEY;

    if (!apiKey) {
      const errorResponse = {
        error:
          "API Key not configured on the server. Make sure to create a .env file.",
      };
      return new Response(JSON.stringify(errorResponse), {
        status: 500,
        headers: { "Content-Type": "application/json" },
      });
    }

    let rawgApiUrl = "";

    // Router: Check which endpoint is being requested
    if (url.pathname === "/api/search") {
      const searchTerm = url.searchParams.get("term");
      if (!searchTerm) {
        return new Response(
          JSON.stringify({ error: "Search term is required." }),
          { status: 400 }
        );
      }
      rawgApiUrl = `https://api.rawg.io/api/games?key=${apiKey}&search=${searchTerm}&page_size=5`;
    } else if (url.pathname === "/api/details") {
      const gameId = url.searchParams.get("id");
      if (!gameId) {
        return new Response(JSON.stringify({ error: "Game ID is required." }), {
          status: 400,
        });
      }
      rawgApiUrl = `https://api.rawg.io/api/games/${gameId}?key=${apiKey}`;
    } else {
      return new Response("Not Found", { status: 404 });
    }

    try {
      console.log(`Forwarding request to: ${url.pathname}`);
      const apiResponse = await fetch(rawgApiUrl);

      // THE FIX: Instead of forwarding the raw response, we read the JSON body.
      // This automatically handles decompression (unpacking).
      const data = await apiResponse.json();

      // Then, we create a NEW response with the clean JSON data.
      // This sends an uncompressed response back to Postman.
      return new Response(JSON.stringify(data), {
        headers: { "Content-Type": "application/json" },
      });
    } catch (error) {
      console.error("Error fetching from RAWG API:", error);
      return new Response(
        JSON.stringify({ error: "Failed to fetch from RAWG API." }),
        { status: 502 }
      );
    }
  },
});

console.log("Bun API Proxy listening on http://localhost:3000");
