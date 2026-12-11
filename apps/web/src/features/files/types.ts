import type { components } from "../../shared/api/schema";

export type FileItem = components["schemas"]["FileItem"];
export type FolderItem = components["schemas"]["FolderItem"];
export type FolderDetail = components["schemas"]["FolderDetail"];
export type FolderTree = components["schemas"]["FolderTree"];
export type FolderPathItem = components["schemas"]["FolderPathItem"];
export type DeletionImpact = components["schemas"]["DeletionImpact"];
export type BatchDeleteResult = components["schemas"]["BatchDeleteResult"];

/** A file found by a search carries the folders above it. */
export type SearchFileItem = FileItem & { path?: FolderPathItem[] };

/** One row of the browser: a folder, a file, or a file found by a search. */
export type ListItem = FolderItem | SearchFileItem;

export interface Selection {
  fileIds: string[];
  folderIds: string[];
}

export function selectionOf(items: readonly ListItem[]): Selection {
  return {
    fileIds: items.filter((item) => item.kind === "file").map((item) => item.id),
    folderIds: items.filter((item) => item.kind === "folder").map((item) => item.id),
  };
}

export function itemKey(item: ListItem): string {
  return `${item.kind}:${item.id}`;
}
