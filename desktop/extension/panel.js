"use strict";

const byId = id => document.getElementById(id);
const local = chrome.storage.local;
byId("profile").textContent = MEDIA_DESKTOP.profileName;
showTask();

function report(element, text, error = false) {
  element.classList.toggle("error", error);
  element.textContent = text;
}

async function showTask() {
  const title = byId("title");
  const prompt = byId("prompt");
  const save = byId("save");
  const clear = byId("clear");
  const copy = byId("copy");
  const status = byId("draft-status");
  const message = byId("task-message");
  byId("task").hidden = false;

  let saved;
  let writing = false;
  function refresh() {
    const empty = !title.value && !prompt.value;
    const changed = title.value !== (saved?.title ?? "") || prompt.value !== (saved?.prompt ?? "");
    copy.disabled = !prompt.value.trim();
    clear.disabled = writing || (!saved && empty && !globalThis.hasVideoImages?.());
    save.disabled = writing || !changed || empty;
    globalThis.refreshVideo?.();
    status.textContent = changed ? "尚未保存" : saved ? "已保存在本机" : "";
  }

  try {
    const { taskDraft } = await local.get("taskDraft");
    if (taskDraft) {
      saved = taskDraft;
      title.value = saved.title;
      prompt.value = saved.prompt;
    }
  } catch {
    report(message, "无法读取本地草稿，请重新打开侧栏。", true);
    return;
  }

  for (const field of [title, prompt]) {
    field.disabled = false;
    field.oninput = () => {
      report(message, "");
      refresh();
    };
  }
  refresh();

  async function write(next) {
    writing = true;
    title.disabled = prompt.disabled = true;
    refresh();
    try {
      if (next) {
        await local.set({ taskDraft: next });
      } else {
        await local.remove("taskDraft");
        title.value = prompt.value = "";
        globalThis.clearVideo?.();
      }
      saved = next;
      report(message, next ? "" : "草稿已清空。");
    } catch {
      report(message, "本地草稿更新失败，请重试。", true);
    } finally {
      title.disabled = prompt.disabled = writing = false;
      refresh();
    }
  }

  globalThis.refreshDraft = refresh;
  save.onclick = () => write({ title: title.value, prompt: prompt.value });
  clear.onclick = () => {
    if (confirm("清空标题、提示词和已选图片？本地草稿也会删除，已上传的图片不受影响。")) return write(null);
  };
  copy.onclick = async () => {
    try {
      const video = globalThis.videoInstruction?.();
      await navigator.clipboard.writeText(video || prompt.value);
      report(message, video ? "已复制视频指令。请按图号顺序手动添加图片。" : "提示词已复制。");
    } catch {
      prompt.select();
      report(message, "复制失败。请用系统快捷键复制选中的提示词。", true);
    }
  };
}
