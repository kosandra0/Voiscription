// Hover labels in the colours of the theme, instead of the yellow or white boxes of the browser. One label serves the
// whole window: every element with a `title` gets it, so pages need nothing special.

const WAIT = 450;
/** Going from one button to the next shows the label without a new wait. */
const QUICK = 350;
const GAP = 8;

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Below the element, above it when there is no room, beside it for `side`; always completely inside the window. */
export function place(el: Box, tip: { width: number; height: number }, view: { width: number; height: number }, side = false): { left: number; top: number } {
  const clamp = (v: number, size: number, room: number) => Math.max(4, Math.min(v, room - size - 4));
  if (side && el.left + el.width + GAP + tip.width <= view.width - 4) {
    return { left: el.left + el.width + GAP, top: clamp(el.top + (el.height - tip.height) / 2, tip.height, view.height) };
  }
  const left = clamp(el.left + (el.width - tip.width) / 2, tip.width, view.width);
  const below = el.top + el.height + GAP;
  const top = below + tip.height <= view.height - 4 ? below : clamp(el.top - tip.height - GAP, tip.height, view.height);
  return { left, top };
}

export function installTooltips(): void {
  const tip = document.createElement("div");
  tip.className = "tooltip";
  tip.setAttribute("aria-hidden", "true");
  let el: HTMLElement | null = null;
  let text = "";
  let timer = 0;
  let hiddenAt = -QUICK;

  const show = () => {
    if (!el?.isConnected || !text) return leave();
    tip.textContent = text;
    if (!tip.isConnected) document.body.append(tip);
    // The widget zooms its page, and positions are given in zoomed units there.
    const zoom = Number(getComputedStyle(document.documentElement).zoom) || 1;
    const at = place(el.getBoundingClientRect(), tip.getBoundingClientRect(), { width: innerWidth, height: innerHeight }, !!el.closest("[data-collapsed] .sidebar"));
    tip.style.left = `${Math.round(at.left / zoom)}px`;
    tip.style.top = `${Math.round(at.top / zoom)}px`;
    tip.classList.add("shown");
  };
  // The title is taken away only while the pointer is on the element, or the browser shows its own box as well.
  const take = () => {
    const title = el?.getAttribute("title");
    if (title == null) return;
    text = title;
    el!.removeAttribute("title");
    if (tip.classList.contains("shown")) show();
  };
  const changes = new MutationObserver(take);
  const leave = () => {
    window.clearTimeout(timer);
    changes.disconnect();
    if (tip.classList.contains("shown")) hiddenAt = performance.now();
    tip.classList.remove("shown");
    if (el && text && !el.hasAttribute("title")) el.setAttribute("title", text);
    el = null;
    text = "";
  };
  const enter = (target: EventTarget | null) => {
    const next = target instanceof Element ? target.closest<HTMLElement>("[title]") : null;
    if (el && target instanceof Node && el.contains(target) && (!next || next === el || next.contains(el))) return;
    leave();
    if (!next) return;
    el = next;
    take();
    if (!text) return leave();
    changes.observe(el, { attributes: true, attributeFilter: ["title"] });
    timer = window.setTimeout(show, performance.now() - hiddenAt < QUICK ? 60 : WAIT);
  };

  document.addEventListener("pointerover", (e) => e.pointerType !== "touch" && enter(e.target));
  document.documentElement.addEventListener("pointerleave", leave);
  document.addEventListener("focusin", (e) => e.target instanceof Element && e.target.matches(":focus-visible") && enter(e.target));
  document.addEventListener("focusout", leave);
  for (const event of ["pointerdown", "keydown", "wheel"]) document.addEventListener(event, hide, { passive: true, capture: true });
  window.addEventListener("blur", leave);

  // After a click the label stays away until the pointer comes back.
  function hide() {
    window.clearTimeout(timer);
    tip.classList.remove("shown");
  }
}

/** No right-click menu anywhere: it belongs to the browser inside the app (Back, Refresh, Save as, Print). */
export function removeContextMenu(): void {
  window.addEventListener("contextmenu", (e) => e.preventDefault(), { capture: true });
}
