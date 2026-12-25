const http = require("node:http");
const fs = require("node:fs/promises");
const path = require("node:path");

const PORT = Number(process.env.PORT) || 3000;
/** @type {Record<string, string>} */
const FILES = {
  "/": "index.html",
  "/style.css": "style.css",
  "/page.js": "page.js",
};
/** @type {Record<string, string>} */
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
};

/** @param {string} name */
function greeting(name) {
  return `Hello, ${name.trim() || "World"}!`;
}

const server = http.createServer(async (request, response) => {
  const url = new URL(request.url ?? "/", "http://localhost");
  if (url.pathname === "/api/greeting") {
    response.setHeader("Content-Type", "application/json");
    response.end(JSON.stringify({ text: greeting(url.searchParams.get("name") ?? "") }));
    return;
  }
  const file = FILES[url.pathname];
  if (!file) {
    response.statusCode = 404;
    response.end("Not found");
    return;
  }
  try {
    const content = await fs.readFile(path.join(__dirname, "public", file));
    response.setHeader("Content-Type", TYPES[path.extname(file)]);
    response.end(content);
  } catch (error) {
    console.error(error);
    response.statusCode = 500;
    response.end("The page could not be read");
  }
});

// Tests start the server themselves.
if (require.main === module) {
  server.listen(PORT, "127.0.0.1", () => {
    console.log(`The service runs at http://127.0.0.1:${PORT}`);
  });
}

module.exports = { greeting, server };
