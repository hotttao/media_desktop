import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const read = name => readFileSync(new URL("../" + name, import.meta.url), "utf8");
const globals = { URL };
runInNewContext(read("muse.js"), globals);
const { problem, prepare, instruction, allowed } = globals.MuseVideo;
const a = { name: "a", type: "image/jpeg", size: 1024 };
const b = { name: "b", type: "image/png", size: 1234 };
const serialize = f => f.name;
const run = () => {};

test("multiple decoded image candidates and one nonempty instruction are required", () => {
  assert.ok(problem([a], "video"));
  assert.ok(problem([a,b], "   "));
  assert.ok(problem([a,{ ...b, size: 0 }]));
  assert.ok(problem([a,{ ...b, type: "image/svg+xml" }]));
  assert.ok(problem([a,{ ...b, size: 9 * 1024 ** 2 }]));
  assert.ok(problem(Array(4).fill({...a, size: 7 * 1024 ** 2})));
  assert.ok(problem(Array(9).fill(a)));
  assert.equal(problem([a,b], "  图 1 和图 2  "), "");
  assert.ok(instruction(3, "摄影棚").includes("图 3"));
});

function fixture() {
  const state = { calls: [], granted: true, tab: { id: 13, url: "https://muse.ai/" }, ready: true };
  state.api = {
    permissions: { request: async args => {
      assert.equal(args.origins.join(), "https://muse.ai/*");
      return state.granted;
    } },
    tabs: { query: async query => {
      assert.ok(query.active && query.currentWindow);
      return [{ ...state.tab }];
    } },
    scripting: { executeScript: async req => {
      state.calls.push(req);
      assert.equal(req.func, run);
      if (!req.args[0]) return [{ documentId: "d", result: { ready: state.ready, error: "draft" } }];
      if (state.lost) throw Error("sensitive connection detail");
      return [{ result: { prepared: req.args[0].images.length, attempted: true } }];
    } },
  };
  return state;
}

test("one ordered batch and exact document, no duplicate on lost response", async () => {
  const f = fixture();
  const out = await prepare([b,a], "场景", f.api, run, serialize);
  assert.equal(out.prepared, 2);
  assert.equal(f.calls.length, 2);
  assert.equal(f.calls[0].args[0], null);
  const op = f.calls[1];
  assert.equal(op.target.tabId, 13);
  assert.equal(op.target.documentIds.join(), "d");
  assert.equal(op.args[0].images.join(), "b,a");
  assert.ok(op.args[0].prompt.endsWith("场景"));
  f.lost = true;
  const lost = await prepare([a,b], "场景", f.api, run, serialize);
  assert.equal(lost.attempted, true);
  assert.doesNotMatch(lost.error, /sensitive/);
  assert.equal(f.calls.length, 4);
});

test("permissions, drafts, lookalike domains and tab changes block data transfer", async () => {
  for (const url of ["http://muse.ai", "https://muse.ai.invalid/", "https://muse.ai:3443/", "https://muse.ai@invalid.test", "chrome://extensions", undefined]) {
    assert.equal(allowed(url), false);
  }
  const f = fixture();
  f.granted = false;
  assert.ok((await prepare([a,b], "go", f.api, run, serialize)).error);
  assert.equal(f.calls.length, 0);
  f.granted = true;
  f.ready = false;
  assert.equal((await prepare([a,b], "go", f.api, run, serialize)).error, "draft");
  f.ready = true;
  assert.ok((await prepare([a,b], "go", f.api, run, file => {
    f.tab.id = 9;
    return file.name;
  })).error);
  assert.ok(f.calls.every(call => call.args[0] === null));
});

test("isolated world refuses a different origin without touching its document", async () => {
  const window = {};
  window.top = window;
  const context = { window, location: { origin: "https://unrelated.invalid" } };
  runInNewContext(read("muse-page.js"), context);
  assert.ok((await context.prepareMusePage(null)).error);
});
