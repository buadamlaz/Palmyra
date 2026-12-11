import {
  type Icon,
  IconFile,
  IconFileText,
  IconFileTypeDoc,
  IconFileTypePdf,
  IconFileTypePpt,
  IconFileTypeXls,
  IconFileZip,
  IconFolderFilled,
  IconMusic,
  IconPhoto,
  IconVideo,
} from "@tabler/icons-react";
import { theme } from "antd";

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

const WORD_TYPES = new Set([
  "application/msword",
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  "application/vnd.oasis.opendocument.text",
  "application/rtf",
]);
const SHEET_TYPES = new Set([
  "application/vnd.ms-excel",
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  "application/vnd.oasis.opendocument.spreadsheet",
  "text/csv",
]);
const SLIDE_TYPES = new Set([
  "application/vnd.ms-powerpoint",
  "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  "application/vnd.oasis.opendocument.presentation",
]);

type Tone =
  | "folder"
  | "image"
  | "video"
  | "audio"
  | "pdf"
  | "word"
  | "sheet"
  | "slides"
  | "archive"
  | "text"
  | "other";

const GLYPHS: Record<Tone, Icon> = {
  folder: IconFolderFilled,
  image: IconPhoto,
  video: IconVideo,
  audio: IconMusic,
  pdf: IconFileTypePdf,
  word: IconFileTypeDoc,
  sheet: IconFileTypeXls,
  slides: IconFileTypePpt,
  archive: IconFileZip,
  text: IconFileText,
  other: IconFile,
};

function toneOf(contentType: string | null): Tone {
  if (contentType === null) {
    return "folder";
  }
  const type = baseType(contentType);
  if (WORD_TYPES.has(type)) {
    return "word";
  }
  if (SHEET_TYPES.has(type)) {
    return "sheet";
  }
  if (SLIDE_TYPES.has(type)) {
    return "slides";
  }
  if (ARCHIVE_TYPES.has(type)) {
    return "archive";
  }
  return previewKind(contentType) ?? "other";
}

/**
 * The coloured file tile of the design package (Palmr v3 coloured its icons
 * by type too): a tinted square with the type's glyph.
 */
export function FileTypeIcon({
  contentType,
  size = 32,
}: {
  /** The stored type of a file; `null` draws a folder. */
  contentType: string | null;
  size?: number;
}) {
  const { token } = theme.useToken();
  const tone = toneOf(contentType);
  const colors: Record<Tone, string> = {
    folder: token.colorPrimary,
    image: token.colorInfo,
    video: "#db2777",
    audio: "#9333ea",
    pdf: token.colorError,
    word: "#2563eb",
    sheet: token.colorSuccess,
    slides: "#ea580c",
    archive: token.colorWarning,
    text: token.colorTextSecondary,
    other: token.colorTextSecondary,
  };
  const color = colors[tone];
  const Glyph = GLYPHS[tone];
  return (
    <span
      aria-hidden="true"
      data-tone={tone}
      style={{
        width: size,
        height: size,
        flex: "none",
        display: "inline-grid",
        placeItems: "center",
        borderRadius: token.borderRadius,
        color,
        background: `color-mix(in srgb, ${color} 14%, transparent)`,
        fontSize: Math.round(size * 0.55),
      }}
    >
      <Glyph focusable="false" width="1em" height="1em" />
    </span>
  );
}
