// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//
// The browser is started with a short address only. For a longer one, such as
// that of a sign-in, it gets a local address that leads there once.
'use strict';
const crypto = require('node:crypto');
const http = require('node:http');

const MOST = 200;
const WAIT = 5 * 60 * 1000;

async function short(address) {
  if (address.length <= MOST || !/^https?:/i.test(address)) return address;
  const way = `/${crypto.randomBytes(12).toString('hex')}`;
  const server = http.createServer((request, response) => {
    const right = request.method === 'GET' && request.url === way;
    // The address goes only to the browser that was sent here.
    response.writeHead(right ? 302 : 404, { ...(right && { Location: new URL(address).href }), 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer', Connection: 'close' });
    response.end();
    if (right) close();
  });
  const timer = setTimeout(() => close(), WAIT);
  const close = () => {
    clearTimeout(timer);
    server.close();
  };
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  server.unref();
  timer.unref();
  return `http://127.0.0.1:${server.address().port}${way}`;
}

/** What a browser understands. `toString` of an address also encodes = and &. */
const written = (uri) => (typeof uri === 'string' ? uri : uri[Symbol.for('anycode.written')] ?? encodeURI(uri.toString(true)));

module.exports = { short, written };
