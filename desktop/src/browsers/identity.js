// Only an explicit, visible self-account ID in account controls qualifies.
// Chat text, profile links, cookies and web storage are never inspected.
(() => {
  if (window !== top || location.origin !== "__TRUSTED_ORIGIN__") return "";
  const visible = node => node.checkVisibility({checkOpacity: true, checkVisibilityCSS: true});
  const controls = Array.from(document.querySelectorAll(
    'header [data-testid="current-user-id"], nav [data-testid="current-user-id"], ' +
    '[role="dialog"] [data-testid="account-id"], [data-testid="user-settings"] [data-testid="user-id"]'
  )).filter(visible);
  const login = Array.from(document.querySelectorAll(
    'nav button, header button, aside button, [data-testid="login-button"]'
  )).some(node => visible(node) && /^(登录|Sign in|Log in)$/i.test(node.innerText.trim()));
  if (login) return controls.length ? "" : "signed_out";
  if (controls.length !== 1) return "";
  const match = /^(?:(?:用户\s*ID|豆包号|Account ID|ID)\s*[:：]?\s*)?([a-zA-Z0-9_-]{5,96})$/i
    .exec(controls[0].innerText.trim());
  return match ? "id:" + match[1] : "";
})()
