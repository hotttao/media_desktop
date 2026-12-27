import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const read = name => readFileSync(new URL("../" + name, import.meta.url), "utf8");
const html = read("panel.html");
const defaults = { profileName: "工作室" };

function startWorker(config, sidePanel) {
  let listener;
  const runtime = {
    id: "fixture",
    getURL: path => "chrome-extension://fixture/" + path,
    getManifest: () => ({ version: "1.2.3" }),
    onMessage: { addListener(fn) { listener = fn; } },
  };
  runInNewContext(read("background.js"), {
    chrome: { runtime, sidePanel },
    MEDIA_DESKTOP: config,
  });
  return listener;
}

const sender = { id: "fixture", url: "chrome-extension://fixture/status.html" };
const probe = { type: "media.probe" };
async function verifyStatus(listener, sidePanel) {
  const reply = await new Promise(resolve => {
    assert.equal(listener(probe, sender, resolve), true);
  });
  assert.deepEqual({ ...reply }, { version: "1.2.3", sidePanel });
}

test("worker accepts only the status page, exposes only version and enabled features", async () => {
  let enabled = false;
  const listener = startWorker(defaults, {
    async setPanelBehavior(options) { enabled = options.openPanelOnActionClick; },
  });
  assert.equal(listener(probe, { ...sender, id: "other" }, assert.fail), false);
  assert.equal(listener(probe, { ...sender, url: sender.url + "?fake" }, assert.fail), false);
  assert.equal(listener({ type: "other" }, sender, assert.fail), false);
  await verifyStatus(listener, true);
  assert.equal(enabled, true);
});

test("unavailable or rejected side panel never reports ready", async () => {
  let calls = 0;
  const sidePanel = { async setPanelBehavior() { calls++; throw Error("denied"); } };

  await verifyStatus(startWorker(defaults, sidePanel), false);
  assert.equal(calls, 1);
  await verifyStatus(startWorker(defaults), false);
});

test("the bundled probe carries the current launch nonce and omits profile data", async () => {
  const config = { ...defaults, nonce: "fixture-launch" };
  const listener = startWorker(config, { async setPanelBehavior() {} });
  const runtime = {
    id: sender.id,
    sendMessage: message => new Promise(resolve => listener(message, sender, resolve)),
  };
  const page = { chrome: { runtime }, MEDIA_DESKTOP: config };
  runInNewContext(read("status.js"), page);
  assert.deepEqual({ ...await page.mediaProbe }, {
    id: sender.id, version: "1.2.3", nonce: config.nonce, sidePanel: true,
  });
});

function storage() {
  const data = {};
  return {
    data,
    async get(keys) {
      const entries = [].concat(keys).map(key => [key, data[key]]);
      return Object.fromEntries(entries);
    },
    async set(update) { Object.assign(data, update); },
    async remove(key) { delete data[key]; },
  };
}

async function panel(config = defaults, local = storage(), clipboard) {
  const elements = {};
  for (const [tag, id] of html.matchAll(/<[^>]*\bid="([^"]+)"[^>]*>/g)) {
    elements[id] = {
      value: "", hidden: tag.includes("hidden"), disabled: tag.includes("disabled"),
      classList: { toggle() {} },
      select() { this.selected = true; },
    };
  }
  const context = {
    chrome: { storage: { local } },
    document: {
      body: { classList: { add() {} } },
      getElementById: id => elements[id],
    },
    navigator: { clipboard },
    MEDIA_DESKTOP: config,
    confirm: () => true,
  };
  runInNewContext(read("panel.js"), context);
  await new Promise(resolve => setImmediate(resolve));
  return { elements, context };
}

test("each feature only reads its own storage and uses text for the profile", async () => {
  const reads = [];
  const local = { async get(keys) { reads.push(...[].concat(keys)); return {}; } };
  const profileName = "<b>示例</b>";
  const side = await panel({ ...defaults, profileName }, local);
  assert.equal(side.elements.profile.textContent, profileName);
  assert.equal(side.elements.task.hidden, false);
  assert.deepEqual(reads, ["taskDraft"]);
});

test("saving, copying and clearing a task leaves site choices untouched", async () => {
  const local = storage();
  local.data.douyin = true;
  let copied;
  const { elements: ui } = await panel(defaults, local, {
    async writeText(value) { copied = value; },
  });
  assert.equal(ui.save.disabled, true);
  ui.title.value = "样例";
  ui.prompt.value = "示例第一行\n第二行";
  ui.prompt.oninput();
  assert.equal(ui.save.disabled, false);
  await ui.save.onclick();
  await ui.copy.onclick();
  assert.equal(copied, ui.prompt.value);
  const { elements: next, context } = await panel(defaults, local);
  assert.equal(next.title.value, ui.title.value);
  assert.equal(next.prompt.value, ui.prompt.value);
  await next.copy.onclick();
  assert.ok(next.prompt.selected);
  context.confirm = () => false;
  await next.clear.onclick();
  assert.ok(local.data.taskDraft);
  context.confirm = () => true;
  await next.clear.onclick();
  assert.deepEqual(local.data, { douyin: true });
  assert.equal(next.prompt.value, "");
  assert.equal(next.title.value, "");
});

test("two profiles never share drafts", async () => {
  const { elements: a } = await panel();
  a.title.value = "A";
  await a.save.onclick();
  assert.equal((await panel()).elements.title.value, "");
});

test("failed reads prevent overwrites, failed writes keep the draft", async () => {
  const denied = async () => { throw Error("private detail"); };
  const { elements: locked } = await panel(defaults, { get: denied });
  assert.ok(locked.save.disabled && locked.clear.disabled);
  assert.match(locked["task-message"].textContent, /无法读取/);
  const { elements: ui } = await panel(defaults, { ...storage(), set: denied });
  ui.title.value = "保留";
  ui.title.oninput();
  await ui.save.onclick();
  assert.equal(ui.title.value, "保留");
  assert.equal(ui.save.disabled, false);
  assert.doesNotMatch(ui["task-message"].textContent, /private detail/);
});

test("only fixed site links open new tabs, without an opener or referrer", () => {
  const links = [...html.matchAll(/<a [^>]*href="([^"]+)"[^>]*>/g)];
  assert.deepEqual(links.map(([, url]) => url), [
    "https://www.doubao.com/chat/", "https://muse.ai/",
  ]);
  for (const [tag] of links) {
    assert.match(tag, /target="_blank"/);
    assert.match(tag, /rel="noopener noreferrer"/);
  }
});
