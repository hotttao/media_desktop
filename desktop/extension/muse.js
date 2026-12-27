"use strict";

// Keep files in the current panel only. Names given to the site carry the
// sequence, never a local path or the original filename.
globalThis.MuseVideo = (() => {
  const formats = new Map([["image/png", "png"], ["image/jpeg", "jpg"], ["image/webp", "webp"]]);
  const mib = 1024 * 1024;
  const origin = "https://muse.ai";

  function problem(files, text) {
    if (files.length > 8) return "一次最多选择 8 张参考图。";
    if (files.some(f => !formats.has(f.type))) return "仅支持 JPG、PNG 和 WebP 图片。";
    if (files.some(f => !f.size || f.size > 8 * mib)) return "请使用非空且不超过 8 MB 的图片。";
    if (files.reduce((n, f) => n + f.size, 0) > 24 * mib) return "图片合计不能超过 24 MB。";
    if (text !== undefined) {
      if (files.length < 2) return "请至少添加 2 张参考图。";
      if (!text.trim()) return "请填写视频提示词。";
      if (text.trim().length > 15000) return "请将视频提示词缩短到 15000 个字符以内。";
    }
    return "";
  }

  function instruction(count, prompt) {
    return "请结合这 " + count + " 张参考图和下面的文字，直接生成一条连贯的视频。图号按附件顺序从图 1 到图 "
      + count + "。请输出视频，不要只回复分镜或文字。\n\n" + prompt.trim();
  }

  function encode(file, index) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve({
        name: "reference-" + String(index + 1).padStart(2, "0") + "." + formats.get(file.type),
        type: file.type,
        data: reader.result.slice(reader.result.indexOf(",") + 1),
      });
      reader.onabort = reader.onerror = () => reject(new Error("read failed"));
      reader.readAsDataURL(file);
    });
  }

  function allowed(url) {
    try { return new URL(url).origin === origin; } catch { return false; }
  }

  // Optional host access is requested only by the user's upload gesture.
  async function prepare(files, text, api, run, serialize = encode) {
    const reason = problem(files, text);
    if (reason) return { error: reason };
    const wrong = { error: "请在当前窗口打开 Muse 的空白新对话，并保持该标签页选中。" };
    const uncertain = { error: "无法确认附件是否齐全。请先检查 Muse 的输入框，避免重复上传。", attempted: true };
    let issued = false;
    try {
      if (!await api.permissions.request({ origins: [origin + "/*"] })) {
        return { error: "未获得 Muse 页面权限，没有交付图片。" };
      }
      const current = async () => {
        const [tab] = await api.tabs.query({ active: true, currentWindow: true });
        return tab?.id && allowed(tab.url) ? tab : null;
      };
      const tab = await current();
      if (!tab) return wrong;
      const [check] = await api.scripting.executeScript({
        target: { tabId: tab.id }, func: run, args: [null],
      });
      if (!check?.documentId || !check.result?.ready) {
        return { error: check?.result?.error || wrong.error };
      }
      const images = await Promise.all(files.map((f, i) => serialize(f, i)));
      const active = await current();
      if (active?.id !== tab.id || active.url !== tab.url) return wrong;
      issued = true;
      const [result] = await api.scripting.executeScript({
        target: { tabId: tab.id, documentIds: [check.documentId] },
        func: run, args: [{ images, prompt: instruction(images.length, text) }],
      });
      return result?.result || uncertain;
    } catch {
      return issued ? uncertain : { error: "无法准备素材。请检查 Muse 页面权限和图片，再试一次。" };
    }
  }

  return Object.freeze({ problem, instruction, prepare, allowed });
})();
