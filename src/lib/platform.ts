// Which kind of device the page runs on. The Android app shows the same pages in a phone layout and leaves out what
// only exists on the desktop (window buttons, shortcuts for the whole system, the tray).
export const isAndroid = typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);

if (isAndroid && typeof document !== "undefined") {
  document.documentElement.dataset.mobile = "";
}

/** Where the app runs, for texts such as "saved on this phone". */
export const HERE = isAndroid ? "this phone" : "this PC";
