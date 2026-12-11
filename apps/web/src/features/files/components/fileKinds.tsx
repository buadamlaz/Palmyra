import {
  IconFile,
  IconFileText,
  IconFileTypePdf,
  IconFileZip,
  IconFolderFilled,
  IconMusic,
  IconPhoto,
  IconVideo,
} from "@tabler/icons-react";
import { resolveApiUrl } from "../../../shared/api/basePath";
import type { ListItem } from "../types";

export type PreviewKind = "image" | "video" | "audio" | "pdf" | "text";

const TEXT_TYPES = new Set([
  "application/json",
  "application/xml",
  "application/javascript",
  "application/x-yaml",
  "application/toml",
]);

const ARCHIVE_TYPES = new Set([
  "application/zip",
  "application/x-7z-compressed",
  "application/x-rar-compressed",
  "application/vnd.rar",
  "application/x-tar",
  "application/gzip",
  "application/x-bzip2",
  "application/x-xz",
]);

function baseType(contentType: string): string {
  return (contentType.split(";")[0] ?? "").trim().toLowerCase();
}

/** How the browser can show a file, from the type the server stored; `null` for none. */
export function previewKind(contentType: string): PreviewKind | null {
  const type = baseType(contentType);
  if (type.startsWith("image/") && type !== "image/svg+xml") {
    return "image";
  }
  if (type.startsWith("video/")) {
    return "video";
  }
  if (type.startsWith("audio/")) {
    return "audio";
  }
  if (type === "application/pdf") {
    return "pdf";
  }
  if (type.startsWith("text/") || TEXT_TYPES.has(type)) {
    return "text";
  }
  return null;
}

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

export function ItemIcon({ item }: { item: ListItem }) {
  if (item.kind === "folder") {
    return <IconFolderFilled {...ICON} />;
  }
  const kind = previewKind(item.contentType);
  if (kind === "image") {
    return <IconPhoto {...ICON} />;
  }
  if (kind === "video") {
    return <IconVideo {...ICON} />;
  }
  if (kind === "audio") {
    return <IconMusic {...ICON} />;
  }
  if (kind === "pdf") {
    return <IconFileTypePdf {...ICON} />;
  }
  if (kind === "text") {
    return <IconFileText {...ICON} />;
  }
  if (ARCHIVE_TYPES.has(baseType(item.contentType))) {
    return <IconFileZip {...ICON} />;
  }
  return <IconFile {...ICON} />;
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
