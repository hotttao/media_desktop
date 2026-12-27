"use strict";

// Runs in an isolated world in one top-level document. Keep this function
// self-contained: executeScript serializes the function without its closure.
globalThis.prepareMusePage = async function prepareMusePage(payload) {
  const conflict = { error: "请打开一个空白的 Muse 新对话。已有文字或附件会保留。" };
  const missing = { error: "没有找到可用的 Muse 输入框。请检查登录、新对话和页面加载状态。" };
  const uncertain = { attempted: true, error: "已尝试添加素材，请在 Muse 核对附件与文字。不要重复上传。" };
  const isMuse = () => window === window.top && location.origin === "https://muse.ai" &&
    document.visibilityState === "visible";
  const modal = () => [...document.querySelectorAll('dialog[open],[role="dialog"],[aria-modal="true"]')]
    .some(e => e.getClientRects().length);
  if (!isMuse() || location.pathname !== "/" || modal()) return missing;
  const visible = e => e.getClientRects().length && getComputedStyle(e).visibility !== "hidden";
  const editable = e => visible(e) && !e.disabled && !e.readOnly &&
    e.getAttribute("aria-disabled") !== "true" && !e.closest('[inert],[aria-hidden="true"]');
  const candidates = [...document.querySelectorAll(
    'textarea,[contenteditable="true"],[contenteditable="plaintext-only"]'
  )].filter(e => editable(e) && !e.parentElement?.closest('[contenteditable="true"]') &&
    !e.closest('[role="search"]') && !/搜索|search/i.test(e.getAttribute("aria-label") || e.placeholder || ""));
  if (candidates.length !== 1) return missing;
  const editor = candidates[0];
  const textarea = editor.tagName === "TEXTAREA";
  const clean = value => value.replace(/[\u200B\uFEFF]/g, "").replace(/\s+/g, " ").trim();
  const contents = () => clean(textarea ? editor.value : editor.innerText);
  const form = editor.closest('form,[role="form"]');
  const scope = form || editor.parentElement?.parentElement?.parentElement?.parentElement;
  if (!scope || contents()) return conflict;
  const running = () => [...scope.querySelectorAll('button,[role="button"]')].some(e =>
    visible(e) && /^(停止|停止生成|停止回复|stop|stop generating|stop response)$/i.test(e.getAttribute("aria-label") || ""));
  if (running()) return { error: "Muse 正在回复，请等待完成后再打开空白对话。" };
  const fileInputs = root => [...root.querySelectorAll('input[type="file"]')].filter(e =>
    !e.disabled && (!e.accept || /image|\.jpg|\.jpeg|\.webp|\.png/i.test(e.accept)));
  // Muse keeps the multi-file control beside its message textarea. Never
  // pick an unrelated upload control elsewhere on the page.
  const inputs = fileInputs(form || editor.parentElement);
  const multiple = inputs.filter(e => e.multiple);
  const paste = !textarea && !inputs.length && !!form;
  if (!paste && (multiple.length !== 1 || inputs.length !== 1)) {
    return { error: "无法确定 Muse 多图入口。请打开首页新对话，或手动添加图片并复制视频指令。" };
  }
  const attachments = () => [...scope.querySelectorAll('img,video,button,[role="button"]')].filter(e => {
    if (!visible(e)) return false;
    if (e.matches("img,video")) return e.src?.startsWith("blob:") ||
      (!e.closest('button,[role="button"]') && e.getBoundingClientRect().width >= 40);
    return /remove (image|photo|attachment|file)|移除(图片|附件|文件)|删除(图片|附件|文件)/i.test(e.getAttribute("aria-label") || "");
  });
  if (inputs.some(e => e.files?.length) || attachments().length) return conflict;
  if (!payload) return { ready: true };

  const { prompt, images } = payload;
  const transfer = new DataTransfer();
  for (const image of images) {
    const bytes = Uint8Array.from(atob(image.data), ch => ch.charCodeAt(0));
    transfer.items.add(new File([bytes], image.name, { type: image.type }));
  }
  const destination = location.href;
  const same = () => isMuse() && !modal() && !running() && scope.contains(editor) && editor.isConnected && location.href === destination;
  if (!same() || contents()) return conflict;
  editor.focus();
  if (textarea) {
    const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set;
    set.call(editor, prompt);
    editor.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: prompt }));
  } else {
    document.execCommand("insertText", false, prompt);
  }
  await new Promise(resolve => setTimeout(resolve, 120));
  if (!same() || contents() !== clean(prompt)) {
    return { error: "Muse 没有保留完整提示词，尚未上传图片。请检查输入框。" };
  }
  if (attachments().length || inputs.some(e => e.files?.length)) return conflict;
  const current = fileInputs(form || editor.parentElement);
  if (current.length !== inputs.length || (!paste && (current[0] !== multiple[0] || !multiple[0].multiple))) {
    return { error: "Muse 的附件控件已变化，尚未上传。请核对输入框。" };
  }
  try {
    if (!paste) {
      const input = multiple[0];
      input.files = transfer.files;
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.dispatchEvent(new Event("change", { bubbles: true }));
    } else {
      // React editors often create a temporary input only while the native
      // picker is open. Use one multi-file paste, never a second fallback.
      editor.dispatchEvent(new ClipboardEvent("paste", {
        clipboardData: transfer, bubbles: true, cancelable: true, composed: true,
      }));
    }
    // Muse renders remove buttons before its thumbnail images are ready.
    // Wait for actual previews to settle. This cannot prove upload completion.
    let stable = 0;
    for (let i = 0; i < 35; i++) {
      await new Promise(resolve => setTimeout(resolve, 200));
      if (!same() || contents() !== clean(prompt)) return uncertain;
      const items = attachments();
      const previews = items.filter(e => e.matches("img"));
      const removals = items.filter(e => !e.matches("img,video"));
      if (previews.length > images.length || removals.length > images.length) return uncertain;
      const ready = previews.length === images.length && previews.every(e => e.complete && e.naturalWidth > 0)
        && (!removals.length || removals.length === images.length);
      stable = ready ? stable + 1 : 0;
      if (stable >= 2) return { attempted: true, prepared: previews.length };
    }
  } catch { return uncertain; }
  return uncertain;
};
