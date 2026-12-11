import { type QueryClient, useMutation, useQueryClient } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { qk } from "../../../shared/api/query-keys";
import type { ListItem, Selection } from "../types";

/** Listings, folders, the tree and the storage figures all change together. */
export function refreshFiles(client: QueryClient) {
  return Promise.all([
    client.invalidateQueries({ queryKey: qk.files.all() }),
    client.invalidateQueries({ queryKey: qk.me.usage() }),
  ]);
}

export function useCreateFolder() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ name, parentId }: { name: string; parentId: string | null }) =>
      apiFetch("post", "/folders", { body: { name, parentId } }),
    onSuccess: () => refreshFiles(client),
  });
}

export function useRename() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ item, name }: { item: ListItem; name: string }) => {
      if (item.kind === "file") {
        await apiFetch("patch", "/files/{id}", { path: { id: item.id }, body: { name } });
      } else {
        await apiFetch("patch", "/folders/{id}", { path: { id: item.id }, body: { name } });
      }
    },
    onSuccess: () => refreshFiles(client),
  });
}

/** Sets or clears (`null`) the description of a file or folder. */
export function useUpdateDescription() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ item, description }: { item: ListItem; description: string | null }) => {
      if (item.kind === "file") {
        await apiFetch("patch", "/files/{id}", { path: { id: item.id }, body: { description } });
      } else {
        await apiFetch("patch", "/folders/{id}", { path: { id: item.id }, body: { description } });
      }
    },
    onSuccess: () => refreshFiles(client),
  });
}

export function useMoveItems() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      selection,
      targetFolderId,
    }: {
      selection: Selection;
      targetFolderId: string | null;
    }) =>
      apiFetch("post", "/files/batch/move", {
        body: {
          fileIds: selection.fileIds,
          folderIds: selection.folderIds,
          targetFolderId,
        },
      }),
    onSuccess: () => refreshFiles(client),
  });
}

export function useDeleteItems() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (selection: Selection) =>
      apiFetch("post", "/files/batch/delete", {
        body: { fileIds: selection.fileIds, folderIds: selection.folderIds },
      }),
    onSettled: () => refreshFiles(client),
  });
}
