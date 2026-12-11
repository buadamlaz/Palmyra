/** File type groups the form offers; the server stores plain extensions. */
export const DOCUMENT_EXTENSIONS = [
  "pdf",
  "doc",
  "docx",
  "xls",
  "xlsx",
  "ppt",
  "pptx",
  "odt",
  "ods",
  "odp",
  "txt",
  "rtf",
  "csv",
  "zip",
  "rar",
  "7z",
] as const;

export const MEDIA_EXTENSIONS = [
  "jpg",
  "jpeg",
  "png",
  "gif",
  "webp",
  "heic",
  "bmp",
  "tiff",
  "mp4",
  "mov",
  "avi",
  "mkv",
  "webm",
  "mp3",
  "wav",
  "m4a",
  "aac",
  "flac",
  "ogg",
] as const;

export const MAX_EXTENSIONS = 50;

export type TypeGroup = "document" | "media" | "other";

export interface TypeChoice {
  groups: TypeGroup[];
  other: string;
}

/** Splits free text the way Palmr v3 did: spaces, commas, dashes or bars. */
export function parseExtensions(text: string): string[] {
  return text
    .split(/[\s,|\-;]+/)
    .map((part) => part.trim().replace(/^\.+/, "").toLowerCase())
    .filter((part) => part !== "");
}

/** The extensions a choice stands for; `null` accepts every type. */
export function extensionsOf(choice: TypeChoice): string[] | null {
  const out = new Set<string>();
  if (choice.groups.includes("document")) {
    DOCUMENT_EXTENSIONS.forEach((ext) => out.add(ext));
  }
  if (choice.groups.includes("media")) {
    MEDIA_EXTENSIONS.forEach((ext) => out.add(ext));
  }
  if (choice.groups.includes("other")) {
    parseExtensions(choice.other).forEach((ext) => out.add(ext));
  }
  return out.size === 0 ? null : [...out];
}

/** Rebuilds the form's choice from what the server stored. */
export function choiceOf(stored: readonly string[] | null): TypeChoice {
  if (stored === null) {
    return { groups: [], other: "" };
  }
  const set = new Set(stored);
  const groups: TypeGroup[] = [];
  const covered = new Set<string>();
  if (DOCUMENT_EXTENSIONS.every((ext) => set.has(ext))) {
    groups.push("document");
    DOCUMENT_EXTENSIONS.forEach((ext) => covered.add(ext));
  }
  if (MEDIA_EXTENSIONS.every((ext) => set.has(ext))) {
    groups.push("media");
    MEDIA_EXTENSIONS.forEach((ext) => covered.add(ext));
  }
  const rest = stored.filter((ext) => !covered.has(ext));
  if (rest.length > 0) {
    groups.push("other");
  }
  return { groups, other: rest.join(", ") };
}

export type SizeUnit = "mb" | "gb";

const UNIT_BYTES: Record<SizeUnit, number> = { mb: 1024 ** 2, gb: 1024 ** 3 };

export function toBytes(value: number | null, unit: SizeUnit): number | null {
  return value === null ? null : Math.round(value * UNIT_BYTES[unit]);
}

/** Bytes as the form shows them: whole gigabytes when they divide evenly, else megabytes. */
export function fromBytes(bytes: number | null): { value: number | null; unit: SizeUnit } {
  if (bytes === null) {
    return { value: null, unit: "gb" };
  }
  if (bytes % UNIT_BYTES.gb === 0) {
    return { value: bytes / UNIT_BYTES.gb, unit: "gb" };
  }
  return { value: Math.max(1, Math.round(bytes / UNIT_BYTES.mb)), unit: "mb" };
}
