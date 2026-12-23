import { startDrag } from "@crabnebula/tauri-plugin-drag";

/** Small file-shaped drag preview, drawn once per extension. */
const icons = new Map<string, string>();
function dragIcon(label: string): string {
  let url = icons.get(label);
  if (url) return url;
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d")!;
  g.fillStyle = "#1e2433";
  g.strokeStyle = "#8b9bff";
  g.lineWidth = 2;
  g.beginPath();
  g.roundRect(8, 4, 48, 56, 8);
  g.fill();
  g.stroke();
  g.fillStyle = "#ffffff";
  g.font = "bold 15px sans-serif";
  g.textAlign = "center";
  g.fillText(label.slice(0, 5).toUpperCase(), 32, 38);
  url = c.toDataURL("image/png");
  icons.set(label, url);
  return url;
}

const THRESHOLD = 6;

/**
 * Svelte action: dragging the element (not its buttons) out of the window hands the files to the OS, so they can
 * be dropped into Explorer, Finder, Discord, browser upload fields... `files()` returns absolute paths (empty = no drag).
 */
export function dragOut(node: HTMLElement, files: () => string[]) {
  let start: { x: number; y: number } | null = null;
  const cleanup = () => {
    start = null;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", cleanup);
  };
  function move(e: PointerEvent) {
    if (!start) return;
    if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < THRESHOLD) return;
    const paths = files();
    cleanup();
    if (!paths.length) return;
    const ext = paths[0].split(".").pop() ?? "file";
    startDrag({ item: paths, icon: dragIcon(ext) }).catch(() => {});
  }
  function down(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button, a, input, select, textarea")) return;
    start = { x: e.clientX, y: e.clientY };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", cleanup);
  }
  node.addEventListener("pointerdown", down);
  return {
    destroy() {
      node.removeEventListener("pointerdown", down);
      cleanup();
    },
  };
}
