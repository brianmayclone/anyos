const assert = require("node:assert");
const { after, before, test } = require("node:test");
const { greeting, server } = require("../server.js");

let address = "";

before(async () => {
  await new Promise((done) => server.listen(0, "127.0.0.1", () => done(null)));
  const place = server.address();
  assert.ok(place && typeof place === "object");
  address = `http://127.0.0.1:${place.port}`;
});
after(() => server.close());

test("greeting", () => {
  assert.strictEqual(greeting(" Ada "), "Hello, Ada!");
  assert.strictEqual(greeting(""), "Hello, World!");
});

test("the page and its data", async () => {
  assert.strictEqual((await fetch(address)).status, 200);
  const answer = await fetch(`${address}/api/greeting?name=Ada`);
  assert.deepStrictEqual(await answer.json(), { text: "Hello, Ada!" });
});

test("unknown addresses", async () => {
  assert.strictEqual((await fetch(`${address}/missing`)).status, 404);
});
