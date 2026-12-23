/** Differences between the systems Refract runs on. Windows is the default; macOS gets its own keys and window frame. */
export const isMac = typeof navigator !== "undefined" && /\bMac OS X\b/.test(navigator.userAgent);

const MAC_KEYS: Record<string, string> = { Ctrl: "⌘", Enter: "↩" };

/** A shortcut as this system writes it: `keys("Ctrl+O")` is "Ctrl+O" on Windows and "⌘O" on macOS. */
export function keys(combo: string): string {
  if (!isMac) return combo;
  return combo.split("+").map((k) => MAC_KEYS[k] ?? k).join("");
}
