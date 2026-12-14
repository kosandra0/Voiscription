// Turns a picture the user picked from their own files into a small square picture address for the profile.
// Done in the interface (canvas). The picture is kept small (under about 45,000 characters) because it travels with the
// other settings to the account when sync is on, and the app keeps nothing larger than 60,000.

const SIZE = 256;
export const PICTURE_TARGET = 45_000;
const ALLOWED = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp"];

export async function pictureFromFile(file: File): Promise<string> {
  if (!ALLOWED.includes(file.type)) throw new Error("Choose a PNG, JPEG, WebP, GIF or BMP picture.");
  if (file.size > 15 * 1024 * 1024) throw new Error("That picture is larger than 15 MB. Choose a smaller one.");
  const url = await new Promise<string>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(new Error("The picture could not be read."));
    r.readAsDataURL(file);
  });
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const i = new Image();
    i.onload = () => resolve(i);
    i.onerror = () => reject(new Error("That file is not a picture the app can open."));
    i.src = url;
  });
  const side = Math.min(img.naturalWidth, img.naturalHeight);
  if (!side) throw new Error("That picture is empty.");
  // Centre crop to a square, shrink, and lower the quality (then the size) until it is small enough.
  for (const [size, qualities] of [[SIZE, [0.86, 0.75, 0.62, 0.5]], [160, [0.8, 0.6, 0.45]]] as const) {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = size;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("The picture could not be prepared.");
    ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, size, size);
    for (const q of qualities) {
      const out = canvas.toDataURL("image/jpeg", q);
      if (out.length <= PICTURE_TARGET) return out;
    }
  }
  throw new Error("That picture could not be made small enough. Choose a simpler one.");
}
