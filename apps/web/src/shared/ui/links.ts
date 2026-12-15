/**
 * Helpers both kinds of public link use: share links (`/s/…`) and upload
 * links (`/r/…`). Nothing here leaves the browser.
 */

/** Copies text, falling back to a hidden field where the async clipboard is missing (plain HTTP). */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const field = document.createElement("textarea");
    field.value = text;
    field.setAttribute("readonly", "");
    field.style.position = "fixed";
    field.style.opacity = "0";
    // Inside the open dialog, if any: a dialog keeps focus within itself, so a
    // field outside it cannot be selected and nothing would be copied.
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const dialog = previous?.closest("[role=dialog]") ?? null;
    (dialog ?? document.body).append(field);
    field.focus({ preventScroll: true });
    field.select();
    // The only copy path an insecure (plain HTTP) page has.
    // eslint-disable-next-line @typescript-eslint/no-deprecated
    document.execCommand("copy");
    field.remove();
    previous?.focus({ preventScroll: true });
  }
}

/** Whether a link password holds both a letter and a digit, as the server requires. */
export function hasLetterAndDigit(value: string): boolean {
  return /\p{L}/u.test(value) && /[0-9]/.test(value);
}

/** A readable random password with a letter and a digit: no look-alike characters. */
export function randomPassword(length = 14): string {
  for (;;) {
    const candidate = randomCharacters(length);
    if (hasLetterAndDigit(candidate)) {
      return candidate;
    }
  }
}

function randomCharacters(length: number): string {
  const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
  // Rejection sampling keeps every character equally likely.
  const limit = 256 - (256 % alphabet.length);
  let out = "";
  while (out.length < length) {
    const bytes = new Uint8Array(length * 2);
    crypto.getRandomValues(bytes);
    for (const byte of bytes) {
      if (byte < limit && out.length < length) {
        out += alphabet[byte % alphabet.length] ?? "";
      }
    }
  }
  return out;
}

/**
 * Saves the QR code drawn inside `box` as a PNG, named after the link.
 * The SVG is rasterised locally.
 */
export async function downloadQr(box: HTMLElement | null, name: string): Promise<void> {
  const svg = box?.querySelector("svg");
  if (svg === null || svg === undefined) {
    return;
  }
  const size = 720;
  const source = new XMLSerializer().serializeToString(svg);
  const url = URL.createObjectURL(new Blob([source], { type: "image/svg+xml" }));
  try {
    const image = new Image();
    await new Promise<void>((resolve, reject) => {
      image.onload = () => {
        resolve();
      };
      image.onerror = () => {
        reject(new Error("qr image"));
      };
      image.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;
    const context = canvas.getContext("2d");
    if (context === null) {
      return;
    }
    context.fillStyle = "#ffffff";
    context.fillRect(0, 0, size, size);
    const margin = size / 12;
    context.drawImage(image, margin, margin, size - 2 * margin, size - 2 * margin);
    const link = document.createElement("a");
    const slug = name
      .replace(/[^\p{L}\p{N}]+/gu, "-")
      .replace(/^-+|-+$/g, "")
      .toLowerCase();
    link.download = `${slug === "" ? "link" : slug}-qr.png`;
    link.href = canvas.toDataURL("image/png");
    link.click();
  } finally {
    URL.revokeObjectURL(url);
  }
}
