// Local development server using Bun
// This file is only used for local development with `bun run dev`
// In production on Vercel, api/index.ts is used as a serverless function

console.log("starting local dev server");

// Import the handler from the main API file
import handler from "./index";

Bun.serve({
  port: 3000,

  async fetch(request) {
    const url = new URL(request.url);

    // Create a mock VercelRequest-like object
    const mockReq: any = {
      url: request.url,
      method: request.method,
      headers: Object.fromEntries(request.headers.entries()),
      query: Object.fromEntries(url.searchParams.entries()),
      body: await request.text(),
    };

    // Create a mock VercelResponse-like object
    let responseData: any = null;
    let statusCode = 200;

    const mockRes: any = {
      status: (code: number) => {
        statusCode = code;
        return mockRes;
      },
      json: (data: any) => {
        responseData = data;
        return mockRes;
      },
    };

    // Call the handler
    await handler(mockReq, mockRes);

    // Return the response
    return new Response(JSON.stringify(responseData), {
      status: statusCode,
      headers: { "Content-Type": "application/json" },
    });
  },
});

console.log("api proxy listening on http://localhost:3000");
