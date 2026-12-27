"use strict";

async function enablePanel() {
  try {
    await chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: true });
    return true;
  } catch {
    return false;
  }
}

const panelReady = enablePanel();

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (sender.id !== chrome.runtime.id ||
      sender.url !== chrome.runtime.getURL("status.html") ||
      message?.type !== "media.probe") return false;

  panelReady.then(sidePanel => sendResponse({
    version: chrome.runtime.getManifest().version,
    sidePanel,
  }));
  return true;
});
