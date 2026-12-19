import type { Host } from "./host";

const names = new Map([
  ["ArrowUp", "up"], ["ArrowDown", "down"], ["ArrowRight", "right"], ["ArrowLeft", "left"],
  ["Enter", "enter"], ["Escape", "escape"], ["Backspace", "backspace"],
]);
const moves = new Map([
  ["h", -1], ["k", -1], ["j", 1], ["l", 1],
  ["left", -1], ["up", -1], ["down", 1], ["right", 1],
]);

export function navigate(host: Host, event: KeyboardEvent) {
  const target = event.target;
  if (!(target instanceof HTMLElement) || event.defaultPrevented || event.isComposing ||
    event.keyCode === 229 || event.metaKey || event.altKey || event.ctrlKey) return;
  const doc = host.target.ownerDocument;
  const popup = host.popup;
  if (doc.querySelector('[role="menu"], [role="listbox"], dialog[open]')) return;
  if (popup) {
    if (event.key === "Escape") return;
    if (!popup.contains(target)) return;
  } else {
    if (doc.querySelector('[role="dialog"], [aria-modal="true"]')) return;
    if (!host.target.contains(target) &&
      !(target === doc.body && doc.querySelectorAll("[data-explorer-board]").length === 1)) return;
  }
  if (target.isContentEditable || target.closest('input, textarea, select, [role="textbox"]')) return;
  const key = names.get(event.key) ?? event.key;
  if (event.key === "Tab") return;
  if (key === "enter" && target.closest("button")) return;
  const { shortcuts } = host.screen.value;
  const action = shortcuts.get(key) ?? (key === "escape" && !popup ? shortcuts.get("/") : undefined);
  if (action) {
    event.preventDefault();
    host.dispatch(action.request);
    return;
  }
  const delta = moves.get(key);
  if (!delta || popup) return;
  const rows = Array.from(host.target.querySelectorAll<HTMLElement>('[data-bijou-node-id^="issue:"]'));
  const index = rows.indexOf(target);
  const next = index < 0 ? rows.find(row => row.ariaPressed === "true") : rows[index + delta];
  if (next) {
    event.preventDefault();
    next.focus();
  }
}
