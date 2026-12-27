"use strict";

(() => {
  const el = id => document.getElementById(id);
  const text = el("prompt");
  const placeholder = text.placeholder;
  const message = el("muse-message");
  const submit = el("prepare-video");
  const input = el("image-files");
  const add = el("add-images");
  const gallery = el("thumbnails");
  const items = [];
  let busy = false;
  let attempted = false;

  function feedback(value, error = false) {
    message.textContent = value;
    message.classList.toggle("error", error);
  }

  globalThis.hasVideoImages = () => !!items.length;
  globalThis.videoInstruction = () => !el("references").hidden && items.length >= 2
    ? MuseVideo.instruction(items.length, text.value) : null;

  function mode(video) {
    el("muse-tab").setAttribute("aria-pressed", String(video));
    el("draft-tab").setAttribute("aria-pressed", String(!video));
    el("references").hidden = el("muse-submit").hidden = !video;
    el("task-heading").textContent = video ? "多图生成视频" : "本地任务";
    text.placeholder = video ? "例如，把图 1 的陶杯放进图 2 的窗边场景。镜头缓慢推近，热气升起，竖屏 8 秒。" : placeholder;
    refresh();
  }
  el("muse-tab").onclick = () => mode(true);
  el("draft-tab").onclick = () => mode(false);

  const files = () => items.map(item => item.file);
  function refresh() {
    el("copy-label").textContent = globalThis.videoInstruction() ? "复制视频指令" : "复制";
    const problem = MuseVideo.problem(files(), text.value);
    submit.disabled = busy || text.disabled || !!problem || attempted;
    submit.title = problem;
    submit.textContent = busy ? "正在准备…" : attempted ? "请在 Muse 核对" : "上传并填入 Muse";
    add.disabled = busy || items.length >= 8;
    el("clear-images").disabled = busy || !items.length;
    el("count").textContent = items.length + " / 8";
    for (const b of gallery.querySelectorAll("button")) b.disabled = busy;
  }
  globalThis.refreshVideo = refresh;

  function render() {
    gallery.replaceChildren();
    items.forEach(({ url }, i) => {
      const box = document.createElement("figure");
      const image = document.createElement("img");
      image.src = url;
      image.alt = "参考图 " + (i + 1);
      const number = document.createElement("figcaption");
      number.textContent = "图 " + (i + 1);
      const controls = document.createElement("div");
      controls.className = "moves";
      box.append(image, number, controls);
      function action(label, icon, change) {
        const b = document.createElement("button");
        b.title = label + "图 " + (i + 1);
        b.setAttribute("aria-label", b.title);
        b.textContent = icon;
        b.onclick = () => {
          if (busy) return;
          change();
          attempted = false;
          feedback("请按现在的图号核对提示词。");
          render();
        };
        controls.append(b);
      }
      if (i) action("前移", "←", () => items.splice(i - 1, 0, items.splice(i, 1)[0]));
      if (i + 1 < items.length) action("后移", "→", () => items.splice(i + 1, 0, items.splice(i, 1)[0]));
      action("移除", "×", () => URL.revokeObjectURL(items.splice(i, 1)[0].url));
      gallery.append(box);
    });
    if (globalThis.refreshDraft && !text.disabled) globalThis.refreshDraft();
    else refresh();
  }

  function clear() {
    if (busy) return;
    for (const { url } of items.splice(0)) URL.revokeObjectURL(url);
    attempted = false;
    feedback("");
    render();
  }
  globalThis.clearVideo = clear;
  el("clear-images").onclick = clear;
  add.onclick = () => input.click();

  async function select(batch) {
    if (busy || !batch.length) return;
    const problem = MuseVideo.problem([...files(), ...batch]);
    if (problem) return feedback(problem, true);
    busy = true;
    refresh();
    try {
      for (const file of batch) {
        const image = await createImageBitmap(file);
        image.close();
      }
      for (const file of batch) items.push({ file, url: URL.createObjectURL(file) });
      attempted = false;
      feedback(items.length < 2 ? "请再添加一张参考图。" : "");
    } catch {
      feedback("有图片无法读取。请确认是有效的 JPG、PNG 或 WebP。", true);
    } finally {
      busy = false;
      render();
    }
  }

  input.onchange = () => {
    const batch = [...input.files];
    input.value = "";
    return select(batch);
  };
  const drop = el("references");
  drop.ondragover = e => { e.preventDefault(); add.classList.add("drag"); };
  drop.ondragleave = () => add.classList.remove("drag");
  drop.ondrop = e => {
    e.preventDefault();
    add.classList.remove("drag");
    return select([...e.dataTransfer.files]);
  };
  text.addEventListener("input", () => {
    if (attempted) {
      attempted = false;
      feedback("请先核对 Muse 中的已有内容。如需再次上传，请打开空白对话。");
    }
    refresh();
  });
  submit.onclick = async () => {
    if (busy || attempted || submit.disabled) return;
    busy = true;
    const controls = [text, el("title"), el("save"), el("clear"), el("draft-tab")];
    const previous = controls.map(c => c.disabled);
    controls.forEach(c => { c.disabled = true; });
    refresh();
    feedback("正在检查 Muse 页面与附件…");
    try {
      const result = await MuseVideo.prepare(files(), text.value, chrome, prepareMusePage);
      attempted = !!result.attempted;
      if (result.error) feedback(result.error, true);
      else feedback("输入框中已检测到 " + result.prepared + " 张参考图。等上传完成，核对顺序及用量后在 Muse 发送。");
    } finally {
      controls.forEach((c, i) => { c.disabled = previous[i]; });
      busy = false;
      refresh();
    }
  };
  refresh();
})();
