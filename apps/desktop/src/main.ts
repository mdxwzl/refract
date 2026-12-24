
import "@fontsource-variable/geist";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { initIdle } from "./lib/idle";
import { isMac } from "./lib/platform";
import { initSegmented } from "./lib/segmented";

document.documentElement.classList.toggle("mac", isMac);

const instance = mount(App, { target: document.getElementById("app")! });
initSegmented();
initIdle();

// Hide the browser's own right-click menu (Back, Reload, Inspect…). Text fields keep it for copy and paste;
// our own menus call preventDefault themselves. In dev, Shift + right-click still opens it for DevTools.
document.addEventListener("contextmenu", (e) => {
  if (import.meta.env.DEV && e.shiftKey) return;
  const el = e.target as HTMLElement | null;
  const editable = el?.closest("input, textarea, [contenteditable=''], [contenteditable='true']");
  const selected = !!window.getSelection()?.toString();
  if (!editable && !selected) e.preventDefault();
});

export default instance;
