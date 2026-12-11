import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { qk } from "../../../shared/api/query-keys";
import type { ListItem, Selection } from "../types";

/** The server's largest page; folders rarely hold more, and the rest load on request. */
export const PAGE_SIZE = 200;

interface ListPage {
  items: ListItem[];
  nextCursor: string | null;
  totalCount: number | null;
}

/** The folders and files directly inside a folder, or at the My Files root. */
export function useBrowse(folderId: string | null, enabled: boolean) {
  return useInfiniteQuery({
    queryKey: qk.files.browse(folderId),
    queryFn: async ({ pageParam, signal }): Promise<ListPage> =>
      apiFetch("get", "/files", {
        query: {
          sort: "name:asc",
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
export function useSearch(query: string, enabled: boolean) {
  return useInfiniteQuery({
    queryKey: qk.files.search(query),
    queryFn: async ({ pageParam, signal }): Promise<ListPage> =>
      apiFetch("get", "/files", {
        query: {
          q: query,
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

/** What a deletion would remove, and which shares would lose items. */
export function useDeletionImpact(selection: Selection | null) {
  return useQuery({
    queryKey: qk.files.impact(selection?.fileIds ?? [], selection?.folderIds ?? []),
    queryFn: () =>
      apiFetch("post", "/files/batch/deletion-impact", {
        body: { fileIds: selection?.fileIds ?? [], folderIds: selection?.folderIds ?? [] },
      }),
    enabled: selection !== null,
    gcTime: 0,
    staleTime: 0,
  });
}
