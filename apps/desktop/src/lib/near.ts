/** Svelte action for long lists: tells whether the element is in or close to the visible part of its scroll area, so
 * that the list can leave out the contents of all other rows. */
const MARGIN = 600; // px above and below, so that rows are there before they scroll into view

type Entry = { io: IntersectionObserver; users: number };
const observers = new Map<Element | null, Entry>();
const callbacks = new WeakMap<Element, (near: boolean) => void>();

function scrollParent(el: Element): Element | null {
  for (let p = el.parentElement; p; p = p.parentElement) if (/auto|scroll/.test(getComputedStyle(p).overflowY)) return p;
  return null;
}

export function near(el: HTMLElement, report: (near: boolean) => void) {
  const root = scrollParent(el);
  let entry = observers.get(root);
  if (!entry) {
    const io = new IntersectionObserver((list) => list.forEach((e) => callbacks.get(e.target)?.(e.isIntersecting)), { root, rootMargin: `${MARGIN}px 0px` });
    observers.set(root, (entry = { io, users: 0 }));
  }
  const used = entry;
  used.users++;
  callbacks.set(el, report);
  used.io.observe(el);
  return {
    destroy() {
      used.io.unobserve(el);
      callbacks.delete(el);
      if (--used.users === 0) {
        used.io.disconnect();
        observers.delete(root);
      }
    },
  };
}
