// Evaluated in a dedicated isolated world of the original top-level document.
// State disappears on navigation. Never fall back to the most recent video.
globalThis.runMuse = async (action, data) => {
  if (window !== top || location.origin !== "https://muse.ai") return { pause: "result_unknown" };
  const visible = e => !!e.getClientRects().length && getComputedStyle(e).visibility !== "hidden";
  const label = e => e.getAttribute("aria-label") || e.title || e.innerText?.trim() || "";
  const controls = root => [...root.querySelectorAll('button,[role="button"],a')].filter(visible);
  const t = document.querySelector("textarea");
  const box = t?.closest('form,[role="form"]') || t?.parentElement?.parentElement?.parentElement?.parentElement;
  const state = globalThis.museOperation;
  const alerts = [...document.querySelectorAll('dialog[open],[role=dialog],[aria-modal=true],[role=alert],[role=alertdialog]')].filter(visible);
  const pay = /购买|付费|收费|支付|余额不足|额度不足|升级|订阅|充值|开通会员|点数不足|checkout|purchase|subscribe|payment|upgrade|\$\s*\d/i;
  const login = /^(登录|立即登录|登入|注册|Log in|Sign in|Sign up)$/i;
  if (alerts.some(e => pay.test(e.innerText)) || box && controls(box).some(e => pay.test(label(e)))) {
    return { pause: "payment_required" };
  }
  if (controls(document).some(e => login.test(label(e))) || document.querySelector("input[type=password]")) {
    return { pause: state ? "confirmation_required" : "login_required" };
  }
  const dialogs = alerts.filter(e => !e.matches('[role=alert]'));
  const unknown = { pause:"result_unknown" };
  if (action === "poll" && state?.preview) {
    if (location.href !== state.url) return unknown;
    if (Date.now() > state.preview.until) return { pause:"delivery_unknown" };
    if (!dialogs.length) return {};
    if (dialogs.length !== 1 || !dialogs[0].matches('[role=dialog]')) return { pause:"confirmation_required" };
    const dialog = dialogs[0];
    // The preview may also contain thumbnails for earlier videos. Check the
    // visible filename and read only the main player inside this dialog.
    if (!dialog.innerText.trim()) return {};
    if (!dialog.innerText.split("\n").some(line => line.trim() === state.preview.name)) return unknown;
    const players = [...dialog.querySelectorAll('[role=group] video')];
    if (!players.length) {
      // A preview opened before the media arrived can remain empty.
      // Close only our own untouched preview and recheck the same reply.
      const close = controls(dialog).filter(e => /^(关闭|Close)$/i.test(label(e)));
      if (!state.reopened && Date.now() - state.preview.opened > 60000 &&
          close.length === 1 && !dialog.querySelector("video,input[type=file]:disabled") &&
          ![...dialog.querySelectorAll("textarea")].some(e => e.value)) {
        state.reopened = state.preview.name;
        state.preview = null;
        close[0].click();
      }
      return {};
    }
    if (players.length !== 1) return unknown;
    const v = players[0];
    if (v.readyState < 2 || !v.videoWidth || !v.videoHeight || !Number.isFinite(v.duration) || v.duration <= 0) return {};
    const src = v.currentSrc || v.src;
    if (!src.startsWith("blob:https://muse.ai/")) return {};
    // Loading a thumbnail or a playable prefix does not prove the whole
    // clip arrived. Wait for a stable player, read the complete blob,
    // and bind the digest to the bytes returned through the pipe.
    if (state.preview.src !== src) {
      state.preview.src = src;
      return {};
    }
    try {
      const r = await fetch(src, {signal:AbortSignal.timeout(8000)});
      if (r.status !== 200) return {};
      const blob = await r.blob();
      if (!dialog.isConnected || !v.isConnected || src !== (v.currentSrc || v.src) ||
          !dialog.innerText.split("\n").some(line => line.trim() === state.preview.name)) return unknown;
      if (blob.size < 32 || (r.headers.has("Content-Length") && Number(r.headers.get("Content-Length")) !== blob.size)) return {};
      if (blob.type !== "video/mp4" || blob.size > 33554432) return { pause:"delivery_unknown" };
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
      state.blob = blob;
      return { bytes:blob.size, sha256:Array.from(digest, n => n.toString(16).padStart(2,"0")).join("") };
    } catch { return {}; }
  }
  if (dialogs.length && !(action === "chunk" && state?.blob)) return { pause:"confirmation_required" };
  if (action === "check") {
    if (document.readyState !== "complete" || !box || !controls(document).some(e => /^(设置|Settings)$/i.test(label(e)))) return {};
    const test = await prepareMusePage(null);
    return test.ready ? { ready:true } : {};
  }
  if (action === "prepare") {
    if (state || !(await runMuse("check")).ready) return { pause:"confirmation_required" };
    data.prompt = MuseVideo.instruction(data.images.length,data.prompt)+"\n任务标记 "+data.token+"（仅供核对，请勿写入画面或回复）。";
    const op = globalThis.museOperation = {
      token: data.token, url: location.href, prompt: data.prompt, sent:false,
      images:data.images.length
    };
    const result = await prepareMusePage({ prompt:data.prompt, images:data.images });
    if (result.prepared !== op.images) return { pause:"upload_unknown" };
    return { ready:true };
  }
  if (!state) return { pause:"result_unknown" };
  if (action === "send") {
    if (state.sent || !box || location.href !== state.url || document.visibilityState !== "visible" ||
        t.value !== state.prompt || !controls(document).some(e => /^(设置|Settings)$/i.test(label(e)))) {
      return { pause:"confirmation_required" };
    }
    const images = [...box.querySelectorAll("img")].filter(visible);
    const buttons = controls(box).filter(e => /^(发送|发送消息|Send|Send message)$/i.test(label(e)));
    if (images.length !== state.images || !images.every(e => e.complete && e.naturalWidth) ||
        buttons.length !== 1 || buttons[0].disabled || buttons[0].getAttribute("aria-disabled")==="true" ||
        box.querySelector('[role=progressbar],[aria-busy=true]')) return {};
    state.sent = true;
    state.before = new Set([...document.querySelectorAll('[data-hatch-thread-media][role=button]')].map(label));
    buttons[0].click();
    return { sent:true };
  }
  if (!state.sent) return { pause:"result_unknown" };
  if (action === "poll") {
    if (location.href !== state.url) return unknown;
    const messages = [...document.querySelectorAll('[role=log] [data-message-item]')];
    const marked = messages.filter(m => m.dataset.messageRole === "user" && m.innerText.includes(state.token));
    if (!marked.length) return state.anchor ? unknown : {};
    if (marked.length !== 1) return unknown;
    const anchor = marked[0];
    if (!anchor.dataset.messageId || (state.anchor && state.anchor !== anchor.dataset.messageId)) return unknown;
    state.anchor = anchor.dataset.messageId;
    const replies = messages.slice(messages.indexOf(anchor) + 1);
    if (replies.some(m => m.parentElement !== anchor.parentElement || m.dataset.messageRole !== "assistant" ||
        !m.dataset.messageTurnId || m.dataset.messageTurnId !== replies[0].dataset.messageTurnId)) return unknown;
    if (replies.some(m => pay.test(m.innerText))) return { pause:"payment_required" };
    if (box && controls(box).some(e => /^(停止|停止生成|停止回复|stop|stop generating|stop response)$/i.test(label(e)))) return {};
    const cards = replies.flatMap(m => [...m.querySelectorAll('[data-hatch-thread-media][role=button][aria-label]')])
      .filter(e => visible(e) && /\.mp4$/i.test(label(e)));
    if (!cards.length) return {};
    if (cards.length !== 1) return unknown;
    if (cards[0].closest('[aria-busy=true]')) return {};
    const match = label(cards[0]).match(/^(?:打开(?:动画)?视频|Open (?:animated )?video)\s*([^/\\\r\n]{1,200}\.mp4)$/i);
    if (!match || state.before.has(label(cards[0]))) return unknown;
    if (state.reopened && state.reopened !== match[1]) return unknown;
    const thumbnail = cards[0].querySelector("img");
    state.firstSeen ??= Date.now();
    if (cards[0].hasAttribute("data-hatch-video-wrapper") &&
        !thumbnail?.naturalWidth && Date.now() - state.firstSeen < 30000) return {};
    state.preview = { name:match[1], opened:Date.now(), until:Date.now()+240000 };
    cards[0].click();
    return {};
  }
  if (action === "chunk" && state.blob) {
    const part = state.blob.slice(data.start,data.start+524288);
    const bytes = new Uint8Array(await part.arrayBuffer());
    let s = "";
    for (let i=0; i<bytes.length; i+=8192) s+=String.fromCharCode(...bytes.subarray(i,i+8192));
    return { content:btoa(s) };
  }
  return { pause:"result_unknown" };
};
