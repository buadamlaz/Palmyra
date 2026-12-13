import { useSyncExternalStore } from "react";
import { resolveApiUrl } from "./basePath";

// Branding images keep their URL when an admin replaces them and are cached
// for a few minutes, so a change made in this tab carries a revision that
// makes the browser fetch the new bytes at once.
let revision = 0;
const listeners = new Set<() => void>();

/** Marks the branding images (logo, favicon) as changed in this tab. */
export function bumpBrandingRevision(now: number = Date.now()): void {
  revision = Math.max(revision + 1, now);
  for (const listener of listeners) {
    listener();
  }
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function snapshot(): number {
  return revision;
}

export function useBrandingRevision(): number {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

/** The resolved URL of a branding image, revision-tagged once it changed in this tab. */
export function brandingAssetUrl(url: string, current: number): string {
  const resolved = resolveApiUrl(url);
  if (current === 0) {
    return resolved;
  }
  return `${resolved}${resolved.includes("?") ? "&" : "?"}v=${String(current)}`;
}

/** Test hook: forgets every revision. */
export function resetBrandingRevision(): void {
  revision = 0;
}
