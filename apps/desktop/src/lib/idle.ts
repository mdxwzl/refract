/** Marks the page (html.is-idle) while the window is hidden or another one is in use; app.css pauses the decorative
 * animations then, so Refract needs no CPU in the background. */
export function initIdle() {
  const update = () => document.documentElement.classList.toggle("is-idle", document.hidden || !document.hasFocus());
  document.addEventListener("visibilitychange", update);
  window.addEventListener("focus", update);
  window.addEventListener("blur", update);
  update();
}

export const isIdle = () => document.documentElement.classList.contains("is-idle");
