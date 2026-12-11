import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { resolveApiUrl } from "../../../shared/api/basePath";
import type { components } from "../../../shared/api/schema";

export type PublicShare = components["schemas"]["PublicShare"];
export type PublicShareListing = components["schemas"]["PublicShareListing"];
export type PublicShareEntry = components["schemas"]["PublicShareEntry"];

const key = {
  meta: (alias: string) => ["public-share", alias, "meta"] as const,
  items: (alias: string, folder: string | null) =>
    ["public-share", alias, "items", folder ?? "root"] as const,
};

/** What a visitor may know before opening the share; a 404 means "not available". */
export function usePublicShare(alias: string) {
  return useQuery({
    queryKey: key.meta(alias),
    queryFn: ({ signal }) => apiFetch("get", "/public/shares/{alias}", { path: { alias }, signal }),
    retry: false,
    refetchOnWindowFocus: false,
  });
}

/** Exchanges the password (or nothing, for an open share) for a grant cookie. */
export function useAuthorizeShare(alias: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (password: string | null) =>
      apiFetch("post", "/public/shares/{alias}/authorize", {
        path: { alias },
        body: password === null ? {} : { password },
      }),
    onSuccess: () => client.invalidateQueries({ queryKey: ["public-share", alias] }),
  });
}

/**
 * An open share still goes through authorize, so every download is tied to a
 * grant. Run as a query: invalidating the share starts it again when a grant ends.
 */
export function useOpenGrant(alias: string, enabled: boolean) {
  const client = useQueryClient();
  return useQuery({
    queryKey: ["public-share", alias, "open-grant"],
    queryFn: async () => {
      await apiFetch("post", "/public/shares/{alias}/authorize", { path: { alias }, body: {} });
      await client.invalidateQueries({ queryKey: key.meta(alias), exact: true });
      return true;
    },
    enabled,
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
}

export function useShareItems(alias: string, folder: string | null, enabled: boolean) {
  return useQuery({
    queryKey: key.items(alias, folder),
    queryFn: ({ signal }) =>
      apiFetch("get", "/public/shares/{alias}/items", {
        path: { alias },
        query: folder === null ? {} : { folder },
        signal,
      }),
    enabled,
    retry: false,
    refetchOnWindowFocus: false,
  });
}

function fileUrl(alias: string, fileId: string, tail: string): string {
  return resolveApiUrl(
    `/api/v1/public/shares/${encodeURIComponent(alias)}/files/${encodeURIComponent(fileId)}/${tail}`,
  );
}

export function sharedPreviewUrl(alias: string, fileId: string): string {
  return fileUrl(alias, fileId, "preview");
}

export function sharedDownloadUrl(alias: string, fileId: string): string {
  return fileUrl(alias, fileId, "content?disposition=attachment");
}

/** Starts a download without leaving the page; the grant cookie goes along. */
export function startSharedDownload(alias: string, fileId: string): void {
  const link = document.createElement("a");
  link.href = sharedDownloadUrl(alias, fileId);
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}

/** What to put in a ZIP; both empty means everything the share holds. */
export interface ArchiveSelection {
  fileIds: readonly string[];
  folderIds: readonly string[];
}

export function sharedArchiveUrl(alias: string, selection: ArchiveSelection): string {
  const query = new URLSearchParams();
  if (selection.fileIds.length > 0) {
    query.set("files", selection.fileIds.join(","));
  }
  if (selection.folderIds.length > 0) {
    query.set("folders", selection.folderIds.join(","));
  }
  const tail = query.size > 0 ? `?${query.toString()}` : "";
  return resolveApiUrl(`/api/v1/public/shares/${encodeURIComponent(alias)}/archive${tail}`);
}

/**
 * Downloads a ZIP through a plain link, so the browser streams it to disk
 * however large it is; the grant cookie goes along.
 */
export function startSharedArchive(alias: string, selection: ArchiveSelection): void {
  const link = document.createElement("a");
  link.href = sharedArchiveUrl(alias, selection);
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}
