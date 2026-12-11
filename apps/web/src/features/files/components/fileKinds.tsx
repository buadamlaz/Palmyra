import { resolveApiUrl } from "../../../shared/api/basePath";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import type { ListItem } from "../types";

export { type PreviewKind, previewKind } from "../../../shared/ui/FileTypeIcon";

/** The coloured file tile of the design package for a row of My Files. */
export function ItemIcon({ item, size = 32 }: { item: ListItem; size?: number }) {
  return (
    <FileTypeIcon contentType={item.kind === "folder" ? null : item.contentType} size={size} />
  );
}

export function previewUrl(fileId: string): string {
  return resolveApiUrl(`/api/v1/files/${encodeURIComponent(fileId)}/preview`);
}

export function downloadUrl(fileId: string): string {
  return resolveApiUrl(
    `/api/v1/files/${encodeURIComponent(fileId)}/content?disposition=attachment`,
  );
}

/** Starts a download without leaving the page: the response is an attachment. */
export function startDownload(fileId: string): void {
  const link = document.createElement("a");
  link.href = downloadUrl(fileId);
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}
