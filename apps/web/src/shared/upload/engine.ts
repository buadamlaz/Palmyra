import { ApiError } from "../errors";
import { randomKey as newKey } from "../random";
import type { PickedFile } from "./pick";
import { ChunkError, createUpload, readOffset, sendChunk, terminate } from "./tus";

/**
 * Bytes per PATCH. Large, so the pause between two requests is rare on a fast
 * line, and below the 100 MB request limit of proxies such as Cloudflare. A
 * dropped request still resumes cheaply: the server keeps its offset every few
 * MiB.
 */
export const CHUNK_BYTES = 90 * 1024 * 1024;
/** Files sent at the same time. */
const PARALLEL = 3;
/** Attempts after a dropped connection or a busy server, per chunk. */
const RETRIES = 6;
const RETRYABLE = new Set([
  "CLIENT_NETWORK_ERROR",
  "CLIENT_OFFLINE",
  "CLIENT_PROXY_BAD_GATEWAY",
  "CLIENT_PROXY_TIMEOUT",
  "TRANSFER_IDLE_TIMEOUT",
  "TRANSFER_BACKPRESSURE",
  "UPLOAD_LOCKED",
  "SERVICE_UNAVAILABLE",
  "RATE_LIMITED",
]);

export type EntryState =
  "preparing" | "queued" | "uploading" | "retrying" | "paused" | "done" | "error" | "canceled";

export interface UploadEntry {
  readonly key: string;
  readonly batchId: string;
  readonly name: string;
  /** `Folder/Sub/name.ext` inside an uploaded folder; empty for a file sent alone. */
  readonly relativePath: string;
  readonly size: number;
  readonly contentType: string;
  readonly sent: number;
  readonly state: EntryState;
  readonly error: unknown;
  /** Bytes per second, smoothed; 0 when idle. */
  readonly speed: number;
}

export interface UploadTarget {
  folderId: string | null;
  /** The folder path shown to the user, e.g. "My Files / Invoices". */
  label: string;
}

/** One file as the server planned it. */
export interface PlannedFile {
  clientId: string;
  itemId: string;
  protocol: string;
  tus?: { createUrl: string } | null;
}

export interface PlanRequest {
  batchId: string;
  target: UploadTarget;
  files: readonly {
    clientId: string;
    name: string;
    sizeBytes: number;
    relativePath?: string;
    declaredContentType?: string;
  }[];
}

/**
 * Where a manager plans, completes and cancels transfer sessions: My Files
 * for a signed-in user, a reverse share for an anonymous uploader.
 */
export interface UploadBackend {
  plan(request: PlanRequest): Promise<{ id: string; files: readonly PlannedFile[] }>;
  /**
   * Finishes a session; throws the server's error while files still finalize.
   * Resolves with the names files were saved under when a name was taken
   * (`report (1).pdf`), so the user can be told.
   */
  complete(sessionId: string): Promise<readonly string[]>;
  cancel(sessionId: string): Promise<void>;
  /** Extra TUS metadata pairs for every file. */
  tusMetadata?: () => readonly (readonly [string, string])[];
}

export interface UploadSnapshot {
  readonly entries: readonly UploadEntry[];
  readonly open: boolean;
  readonly target: UploadTarget;
}

interface Runtime {
  file: File;
  sessionId: string | null;
  itemId: string | null;
  createUrl: string | null;
  uploadUrl: string | null;
  controller: AbortController | null;
  lastTick: number;
  lastSent: number;
}

const ACTIVE: ReadonlySet<EntryState> = new Set(["preparing", "queued", "uploading", "retrying"]);
const SETTLED: ReadonlySet<EntryState> = new Set(["done", "error", "canceled"]);

export function isActive(entry: UploadEntry): boolean {
  return ACTIVE.has(entry.state);
}

const COMPLETE_ATTEMPTS = 20;

/** 250 ms, 500 ms, 1 s, 2 s, then every 4 s. */
export function completePause(attempt: number): number {
  return Math.min(250 * 2 ** attempt, 4000);
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

/**
 * The error code that decides whether a failure is worth another attempt. A
 * rejected fetch (TypeError) is a dropped connection, like an XHR error.
 */
function retryCode(error: unknown): string {
  if (error instanceof ChunkError) {
    return error.error.code;
  }
  if (error instanceof ApiError) {
    return error.code;
  }
  return error instanceof TypeError ? "CLIENT_NETWORK_ERROR" : "";
}

function aborted(signal: AbortSignal): boolean {
  return signal.aborted;
}

/**
 * Every upload of the tab: a queue of files sent with TUS, PARALLEL at a
 * time, chunk by chunk. It outlives pages, so leaving My Files does not
 * stop an upload; the dock shows it everywhere.
 */
export class UploadManager {
  constructor(private readonly backend: UploadBackend) {}

  private snapshot: UploadSnapshot = {
    entries: [],
    open: false,
    target: { folderId: null, label: "" },
  };
  private readonly runtime = new Map<string, Runtime>();
  private readonly listeners = new Set<() => void>();
  private readonly settledListeners = new Set<() => void>();
  private readonly renamedListeners = new Set<(names: readonly string[]) => void>();
  private readonly closedBatches = new Set<string>();

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): UploadSnapshot => this.snapshot;

  /** Called whenever files landed, so listings and usage refresh. */
  onFilesLanded(listener: () => void): () => void {
    this.settledListeners.add(listener);
    return () => {
      this.settledListeners.delete(listener);
    };
  }

  /** Called with the names of files saved under another name than the one sent. */
  onFilesRenamed(listener: (names: readonly string[]) => void): () => void {
    this.renamedListeners.add(listener);
    return () => {
      this.renamedListeners.delete(listener);
    };
  }

  private emit(next: Partial<UploadSnapshot>) {
    this.snapshot = { ...this.snapshot, ...next };
    for (const listener of this.listeners) {
      listener();
    }
  }

  private patch(key: string, change: Partial<UploadEntry>) {
    this.patchMany(new Map([[key, change]]));
  }

  /** Applies several row changes with one new snapshot and one notification. */
  private patchMany(changes: ReadonlyMap<string, Partial<UploadEntry>>) {
    if (changes.size === 0) {
      return;
    }
    this.emit({
      entries: this.snapshot.entries.map((entry) => {
        const change = changes.get(entry.key);
        return change === undefined ? entry : { ...entry, ...change };
      }),
    });
  }

  private entry(key: string): UploadEntry | undefined {
    return this.snapshot.entries.find((entry) => entry.key === key);
  }

  openPanel(target?: UploadTarget) {
    this.emit(target === undefined ? { open: true } : { open: true, target });
  }

  closePanel() {
    this.emit({ open: false });
  }

  /** Drops finished rows; running ones stay. */
  clearFinished() {
    const keep = this.snapshot.entries.filter((entry) => !SETTLED.has(entry.state));
    for (const entry of this.snapshot.entries) {
      if (SETTLED.has(entry.state)) {
        this.runtime.delete(entry.key);
      }
    }
    this.emit({ entries: keep });
  }

  /**
   * Plans the files on the server (quota is reserved there) and queues them.
   * A file of a picked folder keeps its place in the folder tree.
   */
  async add(picked: readonly (File | PickedFile)[], target: UploadTarget): Promise<void> {
    if (picked.length === 0) {
      return;
    }
    const chosen = picked.map((item) =>
      item instanceof File ? { file: item, relativePath: "" } : item,
    );
    const files = chosen.map((item) => item.file);
    const batchId = newKey();
    const added: UploadEntry[] = chosen.map(({ file, relativePath }) => ({
      key: newKey(),
      batchId,
      name: file.name,
      relativePath,
      size: file.size,
      contentType: file.type,
      sent: 0,
      state: "preparing",
      error: null,
      speed: 0,
    }));
    added.forEach((entry, index) => {
      const file = files[index];
      if (file !== undefined) {
        this.runtime.set(entry.key, {
          file,
          sessionId: null,
          itemId: null,
          createUrl: null,
          uploadUrl: null,
          controller: null,
          lastTick: 0,
          lastSent: 0,
        });
      }
    });
    this.emit({ entries: [...this.snapshot.entries, ...added] });

    try {
      const session = await this.backend.plan({
        batchId,
        target,
        files: added.map((entry) => ({
          clientId: entry.key,
          name: entry.name,
          sizeBytes: entry.size,
          ...(entry.relativePath === "" ? {} : { relativePath: entry.relativePath }),
          ...(entry.contentType === "" ? {} : { declaredContentType: entry.contentType }),
        })),
      });
      const changes = new Map<string, Partial<UploadEntry>>();
      for (const item of session.files) {
        const runtime = this.runtime.get(item.clientId);
        if (runtime === undefined) {
          continue;
        }
        runtime.sessionId = session.id;
        runtime.itemId = item.itemId;
        // A row canceled while the batch was being planned stays canceled.
        if (this.entry(item.clientId)?.state !== "preparing") {
          continue;
        }
        if (item.protocol === "tus" && item.tus) {
          runtime.createUrl = item.tus.createUrl;
          changes.set(item.clientId, { state: "queued" });
        } else {
          changes.set(item.clientId, { state: "error", error: "unsupported" });
        }
      }
      this.patchMany(changes);
      const batch = this.snapshot.entries.filter((entry) => entry.batchId === batchId);
      if (batch.every((entry) => entry.state === "canceled")) {
        // Everything was canceled before it started: release the reserved quota now.
        this.closedBatches.add(batchId);
        void this.backend.cancel(session.id).catch(() => undefined);
        return;
      }
    } catch (error) {
      const changes = new Map<string, Partial<UploadEntry>>();
      for (const entry of added) {
        if (this.entry(entry.key)?.state === "preparing") {
          changes.set(entry.key, { state: "error", error });
        }
      }
      this.patchMany(changes);
      return;
    }
    this.pump();
  }

  pause(key: string) {
    const entry = this.entry(key);
    if (entry === undefined || !ACTIVE.has(entry.state) || entry.state === "preparing") {
      return;
    }
    this.runtime.get(key)?.controller?.abort();
    this.patch(key, { state: "paused", speed: 0 });
    this.pump();
  }

  resume(key: string) {
    const entry = this.entry(key);
    const retryable =
      entry?.state === "error" &&
      entry.error !== "unsupported" &&
      this.runtime.get(key)?.createUrl != null &&
      !this.closedBatches.has(entry.batchId);
    if (entry?.state === "paused" || retryable) {
      this.patch(key, { state: "queued", error: null });
      this.pump();
    }
  }

  pauseAll() {
    for (const entry of this.snapshot.entries) {
      this.pause(entry.key);
    }
  }

  resumeAll() {
    for (const entry of this.snapshot.entries) {
      if (entry.state === "paused") {
        this.resume(entry.key);
      }
    }
  }

  cancel(key: string) {
    const entry = this.entry(key);
    const runtime = this.runtime.get(key);
    if (entry === undefined || SETTLED.has(entry.state)) {
      return;
    }
    runtime?.controller?.abort();
    if (runtime?.uploadUrl) {
      void terminate(runtime.uploadUrl);
    }
    this.patch(key, { state: "canceled", speed: 0 });
    this.pump();
  }

  private pump() {
    const running = this.snapshot.entries.filter(
      (entry) => entry.state === "uploading" || entry.state === "retrying",
    ).length;
    const next = this.snapshot.entries
      .filter((entry) => entry.state === "queued")
      .slice(0, Math.max(0, PARALLEL - running));
    this.patchMany(new Map(next.map((entry) => [entry.key, { state: "uploading" as const }])));
    for (const entry of next) {
      void this.send(entry.key);
    }
    this.closeSettledBatches();
  }

  private async send(key: string) {
    const runtime = this.runtime.get(key);
    const entry = this.entry(key);
    if (runtime === undefined || entry === undefined || runtime.createUrl === null) {
      return;
    }
    const controller = new AbortController();
    runtime.controller = controller;
    const { signal } = controller;
    let attempt = 0;
    try {
      if (runtime.uploadUrl === null) {
        const created = await createUpload(
          {
            createUrl: runtime.createUrl,
            transferSessionId: runtime.sessionId ?? "",
            itemId: runtime.itemId ?? "",
            name: entry.name,
            relativePath: entry.relativePath,
            contentType: entry.contentType,
            size: entry.size,
            extra: this.backend.tusMetadata?.() ?? [],
          },
          signal,
        );
        runtime.uploadUrl = created.uploadUrl;
        this.patch(key, { sent: created.offset });
      } else {
        this.patch(key, { sent: await readOffset(runtime.uploadUrl, signal) });
      }
      let sent = this.entry(key)?.sent ?? 0;
      runtime.lastTick = performance.now();
      runtime.lastSent = sent;
      // After a failure the server's offset is read back before the next chunk.
      let recheck = false;
      while (sent < entry.size) {
        try {
          if (recheck) {
            sent = await readOffset(runtime.uploadUrl, signal);
            recheck = false;
            this.progress(key, sent);
            continue;
          }
          const end = Math.min(entry.size, sent + CHUNK_BYTES);
          const from = sent;
          const result = await sendChunk(
            runtime.uploadUrl,
            from,
            runtime.file.slice(from, end),
            signal,
            (chunkSent) => {
              this.progress(key, from + chunkSent);
            },
          );
          sent = result.offset;
          attempt = 0;
          this.progress(key, sent);
          if (this.entry(key)?.state === "retrying") {
            this.patch(key, { state: "uploading" });
          }
        } catch (error) {
          if (signal.aborted) {
            return;
          }
          if (error instanceof ChunkError && error.offset !== null) {
            sent = error.offset;
            continue;
          }
          if (!RETRYABLE.has(retryCode(error)) || attempt >= RETRIES) {
            throw error instanceof ChunkError ? error.error : error;
          }
          attempt += 1;
          this.patch(key, { state: "retrying", speed: 0 });
          const delay =
            error instanceof ChunkError && error.retryAfterSeconds !== null
              ? error.retryAfterSeconds * 1000
              : Math.min(30_000, 1000 * 2 ** (attempt - 1));
          await wait(delay);
          // Pausing or canceling during the wait aborts the signal.
          if (aborted(signal)) {
            return;
          }
          recheck = true;
        }
      }
      this.patch(key, { state: "done", sent: entry.size, speed: 0 });
    } catch (error) {
      if (signal.aborted) {
        return;
      }
      this.patch(key, { state: "error", error, speed: 0 });
    } finally {
      if (runtime.controller === controller) {
        runtime.controller = null;
      }
      this.pump();
    }
  }

  private progress(key: string, sent: number) {
    const runtime = this.runtime.get(key);
    const entry = this.entry(key);
    if (runtime === undefined || entry === undefined) {
      return;
    }
    const now = performance.now();
    const elapsed = now - runtime.lastTick;
    let speed = entry.speed;
    if (elapsed >= 500) {
      const instant = ((sent - runtime.lastSent) * 1000) / elapsed;
      speed = speed === 0 ? instant : speed * 0.7 + instant * 0.3;
      runtime.lastTick = now;
      runtime.lastSent = sent;
    }
    this.patch(key, { sent, speed: Math.max(0, speed) });
  }

  /**
   * Closes the server session of every batch whose files all settled:
   * completed when something landed, canceled otherwise so the quota held
   * for it is released at once.
   */
  private closeSettledBatches() {
    const batches = new Map<string, UploadEntry[]>();
    for (const entry of this.snapshot.entries) {
      const batch = batches.get(entry.batchId);
      if (batch === undefined) {
        batches.set(entry.batchId, [entry]);
      } else {
        batch.push(entry);
      }
    }
    for (const [batchId, entries] of batches) {
      const open = entries.some((entry) => ACTIVE.has(entry.state) || entry.state === "paused");
      if (open || this.closedBatches.has(batchId)) {
        continue;
      }
      this.closedBatches.add(batchId);
      const sessionId =
        entries.map((entry) => this.runtime.get(entry.key)?.sessionId).find(Boolean) ?? null;
      if (entries.some((entry) => entry.state === "done")) {
        void this.complete(sessionId);
      } else if (sessionId !== null) {
        void this.backend.cancel(sessionId).catch(() => undefined);
      }
    }
  }

  /**
   * Completing waits until the server has finalized every file: while the
   * last file is still being stored it answers TRANSFER_SESSION_STATE_INVALID,
   * so the request is repeated with a growing pause (about a minute in all).
   */
  private async complete(sessionId: string | null) {
    if (sessionId !== null) {
      for (let attempt = 0; attempt < COMPLETE_ATTEMPTS; attempt += 1) {
        try {
          const renamed = await this.backend.complete(sessionId);
          if (renamed.length > 0) {
            for (const listener of this.renamedListeners) {
              listener(renamed);
            }
          }
          break;
        } catch (error) {
          if (!(error instanceof ApiError) || error.code !== "TRANSFER_SESSION_STATE_INVALID") {
            break;
          }
          await wait(completePause(attempt));
        }
      }
    }
    for (const listener of this.settledListeners) {
      listener();
    }
  }
}
