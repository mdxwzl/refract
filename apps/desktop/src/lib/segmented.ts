/**
 * Sliding pill for every `.seg` control, without touching the markup: the selected option is the button with
 * aria-pressed="true". We measure it and hand the box to CSS (--seg-x/y/w/h), which animates the move.
 */
const seen = new WeakSet<HTMLElement>();
let pending = new Set<HTMLElement>();
let frame = 0;

function place(seg: HTMLElement) {
  const sel = seg.querySelector<HTMLElement>(":scope > button[aria-pressed='true']");
  if (!sel || !sel.offsetWidth) {
    seg.classList.remove("seg-on");
    return;
  }
  const s = seg.style;
  s.setProperty("--seg-x", `${sel.offsetLeft}px`);
  s.setProperty("--seg-y", `${sel.offsetTop}px`);
  s.setProperty("--seg-w", `${sel.offsetWidth}px`);
  s.setProperty("--seg-h", `${sel.offsetHeight}px`);
  if (!seg.classList.contains("seg-on")) {
    // first placement: jump there, animate from the next change on
    seg.classList.add("seg-on");
    requestAnimationFrame(() => requestAnimationFrame(() => seg.classList.add("seg-anim")));
  }
}

function flush() {
  frame = 0;
  const list = pending;
  pending = new Set();
  for (const seg of list) if (seg.isConnected) place(seg);
}

function queue(seg: HTMLElement) {
  pending.add(seg);
  if (!frame) frame = requestAnimationFrame(flush);
}

export function initSegmented() {
  const ro = new ResizeObserver((entries) => {
    for (const e of entries) queue(e.target as HTMLElement);
  });
  const adopt = (seg: HTMLElement) => {
    if (!seen.has(seg)) {
      seen.add(seg);
      ro.observe(seg);
    }
    queue(seg);
  };
  const scan = (n: Node) => {
    if (!(n instanceof HTMLElement)) return;
    if (n.classList.contains("seg")) adopt(n);
    n.querySelectorAll<HTMLElement>(".seg").forEach(adopt);
  };
  const mo = new MutationObserver((list) => {
    for (const m of list) {
      if (m.type === "attributes") {
        const seg = (m.target as HTMLElement).parentElement;
        if (seg?.classList.contains("seg")) queue(seg);
      } else {
        m.addedNodes.forEach(scan);
        // options that appear or change text inside an existing control
        const host = m.target instanceof HTMLElement ? m.target : m.target.parentElement; // text nodes have no closest()
        const seg = host?.closest<HTMLElement>(".seg") ?? null;
        if (seg) queue(seg);
      }
    }
  });
  mo.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["aria-pressed", "disabled"] });
  scan(document.body);
  document.fonts?.ready.then(() => document.querySelectorAll<HTMLElement>(".seg").forEach(queue));

  // pause the slow brand animations while the window is hidden
  const vis = () => document.documentElement.classList.toggle("is-hidden", document.hidden);
  document.addEventListener("visibilitychange", vis);
  vis();
}
