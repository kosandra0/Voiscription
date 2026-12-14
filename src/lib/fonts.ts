/** Typefaces that come with Windows: nothing is downloaded, and every one works offline. Hindi and other scripts that a
 * face does not have are drawn with "Nirmala UI" and the fonts of Windows, so every language stays readable. */
export interface FontChoice {
  id: string;
  name: string;
  /** What it is good for, in plain words. */
  note: string;
  text: string;
  display: string;
}

const REST = '"Nirmala UI", "Segoe UI", system-ui, sans-serif';
const SERIF_REST = '"Nirmala UI", "Times New Roman", serif';

export const FONTS: FontChoice[] = [
  { id: "segoe", name: "Segoe UI", note: "The default. Clean and modern.", text: `"Segoe UI Variable Text", "Segoe UI", ${REST}`, display: `"Segoe UI Variable Display", "Segoe UI", ${REST}` },
  { id: "times", name: "Times New Roman", note: "Classic serif for long reading.", text: `"Times New Roman", ${SERIF_REST}`, display: `"Times New Roman", ${SERIF_REST}` },
  { id: "georgia", name: "Georgia", note: "Warm serif made for screens.", text: `Georgia, ${SERIF_REST}`, display: `Georgia, ${SERIF_REST}` },
  { id: "cambria", name: "Cambria", note: "Calm, sturdy serif.", text: `Cambria, ${SERIF_REST}`, display: `Cambria, ${SERIF_REST}` },
  { id: "palatino", name: "Palatino", note: "Elegant, book-like serif.", text: `"Palatino Linotype", "Book Antiqua", Palatino, ${SERIF_REST}`, display: `"Palatino Linotype", "Book Antiqua", Palatino, ${SERIF_REST}` },
  { id: "constantia", name: "Constantia", note: "Soft, gentle serif.", text: `Constantia, ${SERIF_REST}`, display: `Constantia, ${SERIF_REST}` },
  { id: "calibri", name: "Calibri", note: "Rounded and friendly.", text: `Calibri, ${REST}`, display: `Calibri, ${REST}` },
  { id: "candara", name: "Candara", note: "Light, calm sans-serif.", text: `Candara, ${REST}`, display: `Candara, ${REST}` },
  { id: "corbel", name: "Corbel", note: "Clear and relaxed.", text: `Corbel, ${REST}`, display: `Corbel, ${REST}` },
  { id: "verdana", name: "Verdana", note: "Wide and easy to read.", text: `Verdana, ${REST}`, display: `Verdana, ${REST}` },
  { id: "trebuchet", name: "Trebuchet MS", note: "Humanist and lively.", text: `"Trebuchet MS", ${REST}`, display: `"Trebuchet MS", ${REST}` },
];

export function fontOf(id: string | undefined): FontChoice {
  return FONTS.find((f) => f.id === id) ?? FONTS[0]!;
}
