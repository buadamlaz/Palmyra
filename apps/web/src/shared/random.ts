/**
 * A random 128-bit key as 32 hex characters, for idempotency keys and
 * client-side ids. `crypto.randomUUID` exists only in secure contexts (HTTPS
 * or localhost), so an instance reached over plain HTTP on a LAN address
 * would throw; `getRandomValues` works everywhere.
 */
export function randomKey(): string {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
