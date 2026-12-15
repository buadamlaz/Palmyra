/**
 * Files chosen for an upload, from the file picker, the folder picker or a
 * drop, each with its place inside a chosen folder so the folder tree arrives
 * as it was (an InDesign package keeps its Links next to the document).
 */
export interface PickedFile {
  readonly file: File;
  /**
   * `Folder/Sub/name.ext` for a file inside a chosen folder, `/`-separated and
   * starting with the chosen folder's own name; empty for a file chosen alone.
   */
  readonly relativePath: string;
}

/** Files an operating system adds to folders by itself; never part of the work. */
const SYSTEM_FILES = new Set([".ds_store", "thumbs.db", "desktop.ini"]);

export function isSystemFile(name: string): boolean {
  return SYSTEM_FILES.has(name.toLowerCase()) || name.startsWith("._");
}

/** `Folder/Sub/name.ext` from the folder picker; empty where the browser has no such path. */
function folderPathOf(file: File): string {
  // Missing in older browsers and test DOMs, although the type says string.
  const path = (file as { webkitRelativePath?: string }).webkitRelativePath ?? "";
  return path.includes("/") ? path : "";
}

/** Files from an `<input type="file">`, with or without `webkitdirectory`. */
export function fromFileList(files: FileList | readonly File[]): PickedFile[] {
  return [...files]
    .filter((file) => !isSystemFile(file.name))
    .map((file) => ({ file, relativePath: folderPathOf(file) }));
}

function fileOf(entry: FileSystemFileEntry): Promise<File> {
  return new Promise((resolve, reject) => {
    entry.file(resolve, reject);
  });
}

function batchOf(reader: FileSystemDirectoryReader): Promise<FileSystemEntry[]> {
  return new Promise((resolve, reject) => {
    reader.readEntries(resolve, reject);
  });
}

function isFileEntry(entry: FileSystemEntry): entry is FileSystemFileEntry {
  return entry.isFile;
}

function isDirectoryEntry(entry: FileSystemEntry): entry is FileSystemDirectoryEntry {
  return entry.isDirectory;
}

async function walk(entry: FileSystemEntry, parent: string, into: PickedFile[]): Promise<void> {
  if (isFileEntry(entry)) {
    if (isSystemFile(entry.name)) {
      return;
    }
    const file = await fileOf(entry);
    into.push({ file, relativePath: parent === "" ? "" : `${parent}/${entry.name}` });
    return;
  }
  if (isDirectoryEntry(entry)) {
    const path = parent === "" ? entry.name : `${parent}/${entry.name}`;
    const reader = entry.createReader();
    // A directory is read in batches (about 100 entries in Chromium) until one comes back empty.
    for (;;) {
      const batch = await batchOf(reader);
      if (batch.length === 0) {
        return;
      }
      for (const child of batch) {
        await walk(child, path, into);
      }
    }
  }
}

/**
 * The files of a drop, folders walked recursively. Without the entries API
 * (old browsers) only the dropped files themselves are taken.
 */
export async function fromDataTransfer(data: DataTransfer): Promise<PickedFile[]> {
  // Entries must be taken before the first await: the drop data is emptied afterwards.
  const entries = [...data.items]
    .filter((item) => item.kind === "file")
    .map((item) => (typeof item.webkitGetAsEntry === "function" ? item.webkitGetAsEntry() : null));
  if (entries.length === 0 || entries.some((entry) => entry === null)) {
    return fromFileList([...data.files]);
  }
  const picked: PickedFile[] = [];
  for (const entry of entries) {
    if (entry !== null) {
      await walk(entry, "", picked);
    }
  }
  return picked;
}

/** One line of a picked list: a file chosen alone, or a whole chosen folder. */
export type PickedGroup<T> =
  | { kind: "file"; key: string; item: T }
  | { kind: "folder"; key: string; name: string; items: T[] };

/** Groups picked items by the chosen folder they came in, keeping the order they were picked in. */
export function groupPicked<T>(
  items: readonly T[],
  pathOf: (item: T) => string,
  keyOf: (item: T) => string,
): PickedGroup<T>[] {
  const groups: PickedGroup<T>[] = [];
  const folders = new Map<string, { kind: "folder"; key: string; name: string; items: T[] }>();
  for (const item of items) {
    const path = pathOf(item);
    const slash = path.indexOf("/");
    if (slash < 0) {
      groups.push({ kind: "file", key: keyOf(item), item });
      continue;
    }
    const name = path.slice(0, slash);
    const folder = folders.get(name);
    if (folder === undefined) {
      const created = { kind: "folder" as const, key: `folder:${name}`, name, items: [item] };
      folders.set(name, created);
      groups.push(created);
    } else {
      folder.items.push(item);
    }
  }
  return groups;
}
