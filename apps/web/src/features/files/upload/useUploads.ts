import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useSyncExternalStore } from "react";
import { refreshFiles } from "../api/mutations";
import { type UploadSnapshot, uploads } from "./manager";

export function useUploads(): UploadSnapshot {
  return useSyncExternalStore(uploads.subscribe, uploads.getSnapshot);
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
