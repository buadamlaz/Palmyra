import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useSyncExternalStore } from "react";
import { refreshFiles } from "../api/mutations";
import { isActive, type UploadEntry, type UploadSnapshot, uploads } from "./manager";

export function useUploads(): UploadSnapshot {
  return useSyncExternalStore(uploads.subscribe, uploads.getSnapshot);
}

export interface UploadTotals {
  files: number;
  done: number;
  failed: number;
  active: number;
  bytes: number;
  sent: number;
  /** Bytes per second across running files. */
  speed: number;
  /** Seconds left at the current speed; `null` when unknown. */
  eta: number | null;
}

export function totalsOf(entries: readonly UploadEntry[]): UploadTotals {
  let bytes = 0;
  let sent = 0;
  let speed = 0;
  let done = 0;
  let failed = 0;
  let active = 0;
  let files = 0;
  for (const entry of entries) {
    if (entry.state === "canceled") {
      continue;
    }
    files += 1;
    bytes += entry.size;
    sent += Math.min(entry.sent, entry.size);
    speed += entry.speed;
    if (entry.state === "done") {
      done += 1;
    } else if (entry.state === "error") {
      failed += 1;
    } else if (isActive(entry)) {
      active += 1;
    }
  }
  const left = bytes - sent;
  return {
    files,
    done,
    failed,
    active,
    bytes,
    sent,
    speed,
    eta: speed > 0 && left > 0 ? left / speed : null,
  };
}

/**
 * Keeps listings and usage fresh when uploads land, and asks before the tab
 * closes while bytes are still moving. Mounted once, in the app shell.
 */
export function useUploadLifecycle(active: boolean) {
  const client = useQueryClient();
  useEffect(
    () =>
      uploads.onFilesLanded(() => {
        void refreshFiles(client);
      }),
    [client],
  );
  useEffect(() => {
    if (!active) {
      return undefined;
    }
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => {
      window.removeEventListener("beforeunload", warn);
    };
  }, [active]);
}

/** "15 s", "4 min", "2 h" in the page's language. */
export function formatDuration(seconds: number, language: string): string {
  const [value, unit] =
    seconds < 60
      ? [Math.max(1, Math.ceil(seconds)), "second"]
      : seconds < 3600
        ? [Math.ceil(seconds / 60), "minute"]
        : [Math.round((seconds / 3600) * 10) / 10, "hour"];
  return new Intl.NumberFormat(language, { style: "unit", unit, unitDisplay: "short" }).format(
    value,
  );
}
