// Run the extension against a synthetic document. The temporary profile has
// no outbound route, no login, and only the fixture's host permission.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";

const chromium = process.env.MEDIA_DESKTOP_CHROMIUM;
assert.ok(chromium, "Set MEDIA_DESKTOP_CHROMIUM to a Chromium executable");
const dir = mkdtempSync(join(tmpdir(), "muse-panel-"));
const ext = join(dir, "ext");
const panelUrl = "chrome-extension://hnanmodghfbpofjkjhiobankdlpkiokj/panel.html";

function browser() {
  cpSync(new URL("../../", import.meta.url), ext, { recursive: true });
  const path = join(ext, "manifest.json");
  const manifest = JSON.parse(readFileSync(path));
  assert.deepEqual(manifest.optional_host_permissions, ["https://muse.ai/*"]);
  manifest.host_permissions = manifest.optional_host_permissions;
  delete manifest.optional_host_permissions;
  writeFileSync(path, JSON.stringify(manifest));
  const child = spawn(chromium, [
    "--user-data-dir=" + join(dir, "profile"), "--no-first-run", "--no-default-browser-check",
    "--disable-background-networking", "--disable-sync", "--no-proxy-server",
    "--host-resolver-rules=MAP * ~NOTFOUND", "--disable-extensions-except=" + ext,
    "--load-extension=" + ext, "--remote-debugging-pipe", "about:blank",
  ], { stdio: ["ignore", "ignore", "inherit", "pipe", "pipe"] });

  let id = 0, buffer = "";
  const pending = new Map();
  let html;
  function send(method, params = {}, sessionId) {
    return new Promise((resolve, reject) => {
      const seq = ++id;
      const timer = setTimeout(() => reject(Error(method + " timed out")), 12000);
      pending.set(seq, reply => {
        clearTimeout(timer);
        pending.delete(seq);
        if (reply.error) reject(Error(reply.error.message));
        else resolve(reply.result);
      });
      child.stdio[3].write(JSON.stringify({ id: seq, method, params, sessionId }) + "\0");
    });
  }
  child.stdio[4].setEncoding("utf8").on("data", chunk => {
    buffer += chunk;
    const parts = buffer.split("\0");
    buffer = parts.pop();
    for (const part of parts) {
      const msg = JSON.parse(part);
      if (msg.method === "Fetch.requestPaused") {
        const { requestId, resourceType } = msg.params;
        void send("Fetch.fulfillRequest", {
          requestId, responseCode: 200,
          responseHeaders: [{ name: "Content-Type", value: "text/html; charset=UTF-8" }],
          body: Buffer.from(resourceType === "Document" ? html : "").toString("base64"),
        }, msg.sessionId);
      } else pending.get(msg.id)?.(msg);
    }
  });

  async function tab(fixture) {
    const { targetId } = await send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
    const call = (op, params) => send(op, params, sessionId);
    if (fixture) {
      html = fixture;
      await call("Fetch.enable", { patterns: [{ urlPattern: "https://muse.ai/*" }] });
    }
    await call("Page.navigate", { url: fixture ? "https://muse.ai/" : panelUrl });
    async function evaluate(expression) {
      const { result, exceptionDetails } = await call("Runtime.evaluate", {
        expression, awaitPromise: true, returnByValue: true, userGesture: true,
      });
      if (exceptionDetails) throw Error(exceptionDetails.exception?.description || exceptionDetails.text);
      return result.value;
    }
    for (let i = 0; i < 80; i++) {
      if (await evaluate(fixture ? "!!document.querySelector('form')" : "document.getElementById('prompt')?.disabled === false")) {
        return { call, evaluate };
      }
      await wait(50);
    }
    throw Error("test page failed to load");
  }
  const exit = once(child, "exit");
  return { tab, close: async () => {
    try { await send("Browser.close"); } finally { await exit; }
  } };
}
const sample = `<form><textarea></textarea><input type="file" multiple accept="image/*">
  <button>Send</button></form>
  <script>
  const form = document.querySelector("form");
  const record = { changes: 0, clicks: 0, files: [], colors: [] };
  form.onsubmit = e => { e.preventDefault(); record.clicks++; };
  async function add(files) {
    record.changes++;
    for (const f of files) {
      record.files.push(f.name);
      const img = document.createElement("img");
      img.src = URL.createObjectURL(f);
      const canvas = document.createElement("canvas").getContext("2d");
      await img.decode();
      canvas.drawImage(img, 0, 0);
      record.colors.push(canvas.getImageData(0,0,1,1).data[0]);
      form.append(img);
    }
  }
  form.onchange = e => add(e.target.files);
  form.onpaste = e => { e.preventDefault(); add(e.clipboardData.files); };
  </script>`;

async function enter() {
  const el = id => document.getElementById(id);
  el("muse-tab").click();
  const batch = new DataTransfer();
  for (const color of ["#125369", "#fc9a64"]) {
    const c = document.createElement("canvas");
    c.width = 180;
    c.height = 144;
    const g = c.getContext("2d");
    g.fillStyle = color;
    g.fillRect(0, 0, 180, 144);
    g.fillStyle = "#fff7d4";
    if (batch.files.length) {
      g.beginPath();
      g.arc(90, 70, 39, 0, 2 * Math.PI);
      g.fill();
    } else {
      g.fillRect(51, 31, 78, 78);
    }
    batch.items.add(new File([await new Promise(r => c.toBlob(r))], "private.png", {type:"image/png"}));
  }
  el("image-files").files = batch.files;
  await el("image-files").onchange();
  document.querySelector('[aria-label="后移图 1"]').click();
  el("title").value = "色彩与几何";
  el("prompt").value = "让图 1 的圆形从画面左侧滚入，轻轻碰到图 2 的方块后停下。固定镜头，柔和光线，无声。";
  el("prompt").dispatchEvent(new Event("input"));
  await el("save").onclick();
  return Object.keys((await chrome.storage.local.get("taskDraft")).taskDraft).sort();
}

const app = browser();
try {
  const panel = await app.tab();
  await panel.call("Emulation.setDeviceMetricsOverride", { width: 400, height: 940, deviceScaleFactor: 1, mobile: false });
  assert.deepEqual(await panel.evaluate("(" + enter + ")()"), ["prompt","title"]);
  if (process.env.MUSE_PREVIEW_PATH) {
    const { data } = await panel.call("Page.captureScreenshot", { format: "png" });
    writeFileSync(process.env.MUSE_PREVIEW_PATH, Buffer.from(data,"base64"));
  }
  const submit = () => panel.evaluate(`(async () => {
    const button = document.getElementById("prepare-video");
    await Promise.all([button.onclick(), button.onclick()]);
    return document.getElementById("muse-message").textContent;
  })()`);
  for (const [conflict, expected] of [
    ['<button aria-label="停止"></button>', /正在回复/],
    ['<input type="file" multiple>', /多图入口/],
    ['<div role="dialog">login</div>', /登录/],
    ['<button aria-label="移除附件"></button>', /保留/],
  ]) {
    const page = await app.tab(sample.replace("</form>", conflict + "</form>"));
    assert.match(await submit(), expected);
    assert.equal(await page.evaluate("record.changes"), 0);
    assert.equal(await page.evaluate("form.firstElementChild.value"), "");
  }
  const home = sample
    .replace("<form>", '<form></form><div id="composer"><div><div><div>')
    .replace("<textarea>", '<textarea aria-label="消息">')
    .replace("<button>Send</button></form>", '</div><button aria-label="发送">Send</button></div></div></div>')
    .replace('document.querySelector("form")', 'document.getElementById("composer")')
    .replace('form.onsubmit', 'form.onclick')
    .replace('record.changes++;', `record.changes++;
      for (const file of files) {
        const remove = document.createElement("button");
        remove.setAttribute("aria-label","移除附件");
        form.append(remove);
      }
      await new Promise(resolve => setTimeout(resolve, 600));`);
  const rich = sample.replace(/<textarea>.*image\/\*">/, '<div contenteditable="true"></div>');
  for (const fixture of [sample, rich, home]) {
    const page = await app.tab(fixture);
    const field = fixture === rich ? 'form.firstElementChild.innerText' : 'document.querySelector("textarea").value';
    await page.evaluate(field + '="draft"');
    assert.match(await submit(), /保留/);
    assert.equal(await page.evaluate(field), "draft");
    assert.equal(await page.evaluate("record.changes"), 0);
    await page.evaluate(field + '=""');
    assert.match(await submit(), /检测到 2/);
    await submit();
    assert.deepEqual(await page.evaluate("record"), {
      changes: 1, clicks: 0, files: ["reference-01.png","reference-02.png"], colors: [252,18],
    });
    assert.match(await page.evaluate(field), /2 张参考图.*生成.*视频[\s\S]*图 1 的圆形.*图 2 的方块/);
    await panel.evaluate("document.querySelector('[aria-label=\"前移图 2\"]').click()");
    assert.match(await submit(), /保留/);
    await panel.evaluate("document.querySelector('[aria-label=\"后移图 1\"]').click()");
  }
  assert.deepEqual(await panel.evaluate(`(async () => {
    window.confirm = () => true;
    await document.getElementById("clear").onclick();
    return [document.querySelectorAll("figure").length,document.getElementById("prepare-video").disabled,
      document.getElementById("prompt").value,Object.keys(await chrome.storage.local.get(null)).length];
  })()`), [0,true,"",0]);
  console.log("Muse fixture passed: ordered files, paste, text, conflict protection, no double upload or send");
} finally {
  await app.close();
  rmSync(dir, { recursive: true, force: true });
}
