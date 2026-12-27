// Only the bundled service worker can answer an internal runtime message.
globalThis.mediaProbe = chrome.runtime.sendMessage({type: "media.probe"})
  .then(reply => ({
    id: chrome.runtime.id,
    nonce: globalThis.MEDIA_DESKTOP.nonce,
    version: reply.version,
    sidePanel: reply.sidePanel,
  }))
  .catch(() => null);
