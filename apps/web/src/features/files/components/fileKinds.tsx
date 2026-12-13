import { resolveApiUrl } from "../../../shared/api/basePath";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import { type ListItem, type Selection, selectionOf } from "../types";

/** The coloured file tile of the design package for a row of My Files. */
export function ItemIcon({ item, size = 32 }: { item: ListItem; size?: number }) {
  return (
    <FileTypeIcon contentType={item.kind === "folder" ? null : item.contentType} size={size} />
  );
}

export function downloadUrl(fileId: string): string {
  return resolveApiUrl(`/api/v1/files/${encodeURIComponent(fileId)}/content`);
}

/** One ZIP of selected files and folders, each folder with everything below it. */
function archiveUrl(selection: Selection): string {
  const query = new URLSearchParams();
  if (selection.fileIds.length > 0) {
    query.set("files", selection.fileIds.join(","));
  }
  if (selection.folderIds.length > 0) {
    query.set("folders", selection.folderIds.join(","));
  }
  return resolveApiUrl(`/api/v1/files/archive?${query.toString()}`);
}

/**
 * Follows a plain link without leaving the page: the response is an
 * attachment, so the browser streams it to disk however large it is.
 */
function follow(href: string): void {
  const link = document.createElement("a");
  link.href = href;
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}

/** Starts a download without leaving the page: the response is an attachment. */
export function startDownload(fileId: string): void {
  follow(downloadUrl(fileId));
}

/**
 * Downloads a selection as one browser download: a single file as itself,
 * anything more (several items, or any folder) as one ZIP.
 */
export function downloadSelection(items: readonly ListItem[]): void {
  const [only] = items;
  if (only === undefined) {
    return;
  }
  if (items.length === 1 && only.kind === "file") {
    startDownload(only.id);
    return;
  }
  follow(archiveUrl(selectionOf(items)));
}
