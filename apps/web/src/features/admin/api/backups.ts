import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { API_PREFIX, resolveApiUrl } from "../../../shared/api/basePath";
import { qk } from "../../../shared/api/query-keys";
import type { components } from "../../../shared/api/schema";

export type BackupOverview = components["schemas"]["BackupOverview"];
export type BackupSchedule = components["schemas"]["BackupSchedule"];
export type BackupFrequency = components["schemas"]["BackupFrequency"];
export type Backup = components["schemas"]["BackupView"];

/** Where a backup is downloaded; the server sends it as an attachment. */
export function backupDownloadUrl(name: string): string {
  return resolveApiUrl(`${API_PREFIX}/admin/backups/${encodeURIComponent(name)}`);
}

export function useBackups() {
  return useQuery({
    queryKey: qk.admin.backups(),
    queryFn: ({ signal }) => apiFetch("get", "/admin/backups", { signal }),
  });
}

export function useSaveBackupSchedule() {
  const client = useQueryClient();
  return useMutation({
    mutationKey: ["admin", "backups", "schedule"],
    mutationFn: (body: BackupSchedule) => apiFetch("put", "/admin/backups/schedule", { body }),
    onSuccess: () => client.invalidateQueries({ queryKey: qk.admin.backups() }),
  });
}

export function useCreateBackup() {
  const client = useQueryClient();
  return useMutation({
    mutationKey: ["admin", "backups", "create"],
    mutationFn: () => apiFetch("post", "/admin/backups", {}),
    onSuccess: () => client.invalidateQueries({ queryKey: qk.admin.backups() }),
  });
}

/**
 * Confirms the backup exists and the sign-in is recent before the browser is
 * sent to the download: a stale sign-in asks for the password first (the
 * recent-sign-in prompt replays this check), instead of the browser opening
 * an error page.
 */
export function useDownloadBackup() {
  return useMutation({
    mutationKey: ["admin", "backups", "download"],
    mutationFn: (name: string) =>
      apiFetch("post", "/admin/backups/{name}/check", { path: { name } }).then(() => name),
    // Here, not in mutate(): a replay after the recent-sign-in prompt runs it too.
    onSuccess: (name) => {
      startDownload(backupDownloadUrl(name));
    },
  });
}

/** A temporary anchor, so the browser streams the archive to disk. */
function startDownload(url: string) {
  const link = document.createElement("a");
  link.href = url;
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}

export function useDeleteBackup() {
  const client = useQueryClient();
  return useMutation({
    mutationKey: ["admin", "backups", "delete"],
    mutationFn: (name: string) => apiFetch("delete", "/admin/backups/{name}", { path: { name } }),
    onSuccess: () => client.invalidateQueries({ queryKey: qk.admin.backups() }),
  });
}
