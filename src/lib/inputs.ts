// Windows (WebView2) offers earlier entries of a text box in a plain system list, for example the saved display name under
// the name field. That list does not follow the theme, and nobody asked for it, so it is switched off for every text box,
// including the ones that appear later. Password boxes keep their own behaviour.

const BOXES = 'input:not([type]), input[type="text"], input[type="search"], input[type="email"], input[type="url"], input[type="tel"], input[type="number"], textarea';

export function quiet(box: Element): void {
  if (!box.hasAttribute("autocomplete")) box.setAttribute("autocomplete", "off");
}

export function installNoAutofill(root: Document = document): void {
  const all = (from: ParentNode) => from.querySelectorAll(BOXES).forEach(quiet);
  all(root);
  new MutationObserver((changes) => {
    for (const c of changes) {
      c.addedNodes.forEach((n) => {
        if (n.nodeType !== 1) return;
        const el = n as Element;
        if (el.matches(BOXES)) quiet(el);
        all(el);
      });
    }
  }).observe(root.documentElement, { childList: true, subtree: true });
}
