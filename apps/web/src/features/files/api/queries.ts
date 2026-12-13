import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { qk } from "../../../shared/api/query-keys";
import type { ListItem, Selection } from "../types";

/** The server's largest page; folders rarely hold more, and the rest load on request. */
export const PAGE_SIZE = 200;

/** The orders the listing offers; the server sorts, folders first. */
export const SORT_ORDERS = [
  "name:asc",
  "name:desc",
  "updatedAt:desc",
  "updatedAt:asc",
  "size:desc",
  "size:asc",
] as const;
export type SortOrder = (typeof SORT_ORDERS)[number];

export function isSortOrder(value: unknown): value is SortOrder {
  return typeof value === "string" && (SORT_ORDERS as readonly string[]).includes(value);
}

interface ListPage {
  items: ListItem[];
  nextCursor: string | null;
  totalCount: number | null;
}

/** The folders and files directly inside a folder, or at the My Files root. */
export function useBrowse(folderId: string | null, sort: SortOrder, enabled: boolean) {
  return useInfiniteQuery({
    queryKey: qk.files.browse(folderId, sort),
    queryFn: async ({ pageParam, signal }): Promise<ListPage> =>
      apiFetch("get", "/files", {
        query: {
          sort,
          limit: PAGE_SIZE,
          ...(folderId === null ? {} : { folderId }),
          ...(pageParam === null ? {} : { cursor: pageParam }),
        },
        signal,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.nextCursor,
    enabled,
  });
}

/** Files anywhere in My Files whose name matches the query. */
export function useSearch(query: string, sort: SortOrder, enabled: boolean) {
  return useInfiniteQuery({
    queryKey: qk.files.search(query, sort),
    queryFn: async ({ pageParam, signal }): Promise<ListPage> =>
      apiFetch("get", "/files", {
        query: {
          q: query,
          sort,
          limit: PAGE_SIZE,
          ...(pageParam === null ? {} : { cursor: pageParam }),
        },
        signal,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.nextCursor,
    enabled,
  });
}

/** A folder with the path from the root down to it, for the breadcrumb. */
export function useFolder(folderId: string | null) {
  return useQuery({
    queryKey: qk.files.folder(folderId ?? ""),
    queryFn: ({ signal }) =>
      apiFetch("get", "/folders/{id}", { path: { id: folderId ?? "" }, signal }),
    enabled: folderId !== null,
  });
}

/** Every folder, as a flat breadth-first list, for choosing a destination. */
export function useFolderTree(enabled: boolean) {
  return useQuery({
    queryKey: qk.files.tree(),
    queryFn: ({ signal }) => apiFetch("get", "/folders/tree", { signal }),
    enabled,
  });
}

/**
 * What a deletion would remove, and which shares would lose items. Once the
 * deletion has started the answer is frozen: refetching it for items that
 * no longer exist would only produce a 404.
 */
export function useDeletionImpact(selection: Selection | null, frozen = false) {
  return useQuery({
    queryKey: qk.files.impact(selection?.fileIds ?? [], selection?.folderIds ?? []),
    queryFn: () =>
      apiFetch("post", "/files/batch/deletion-impact", {
        body: { fileIds: selection?.fileIds ?? [], folderIds: selection?.folderIds ?? [] },
      }),
    enabled: selection !== null && !frozen,
    gcTime: 0,
    staleTime: 0,
  });
}

/** The caller's usage and limits; the drop zone shows the per-file maximum. */
export function useUsageLimits() {
  return useQuery({
    queryKey: qk.me.usage(),
    queryFn: ({ signal }) => apiFetch("get", "/profile/usage", { signal }),
  });
}

export function useRecentFiles(limit: number) {
  return useQuery({
    queryKey: qk.files.recent(limit),
    queryFn: ({ signal }) => apiFetch("get", "/files/recent", { query: { limit }, signal }),
  });
}
