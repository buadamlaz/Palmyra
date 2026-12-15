import { resolveApiUrl } from "../api/basePath";
import { CSRF_HEADER, readCsrfToken } from "../api/csrf";
import { ApiError, type ErrorCode } from "../errors";

/**
 * A small TUS 1.0 client for the server's `/uploads/tus` endpoints: create,
 * send one chunk, read the offset back, terminate. Chunks go through
 * XMLHttpRequest because fetch cannot report upload progress.
 */

const TUS_VERSION = "1.0.0";
const OCTETS = "application/offset+octet-stream";

export interface TusTarget {
  createUrl: string;
  transferSessionId: string;
  itemId: string;
  name: string;
  /** `Folder/Sub/name.ext` for a file inside an uploaded folder; empty otherwise. */
  relativePath?: string;
  contentType: string;
  size: number;
  /** Further metadata pairs a backend needs, e.g. a reverse share session. */
  extra?: readonly (readonly [string, string])[];
}

export interface Created {
  uploadUrl: string;
  offset: number;
}

function base64(value: string): string {
  let binary = "";
  for (const byte of new TextEncoder().encode(value)) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary);
}

function metadata(target: TusTarget): string {
  const pairs: [string, string][] = [
    ["filename", target.name],
    ["transferSessionId", target.transferSessionId],
    ["itemId", target.itemId],
  ];
  if (target.contentType !== "") {
    pairs.push(["filetype", target.contentType]);
  }
  if (target.relativePath !== undefined && target.relativePath !== "") {
    pairs.push(["relativePath", target.relativePath]);
  }
  for (const [key, value] of target.extra ?? []) {
    pairs.push([key, value]);
  }
  return pairs.map(([key, value]) => `${key} ${base64(value)}`).join(",");
}

function csrf(): string {
  return readCsrfToken() ?? "";
}

/** Resolves a server path such as `/api/v1/uploads/tus` against the app's base. */
function absolute(url: string): string {
  if (/^https?:\/\//i.test(url)) {
    const parsed = new URL(url);
    if (parsed.origin !== window.location.origin) {
      throw clientError("CLIENT_UNEXPECTED_RESPONSE", 0, url);
    }
    return parsed.toString();
  }
  return resolveApiUrl(url);
}

function clientError(code: ErrorCode, status: number, path: string): ApiError {
  return new ApiError({
    code,
    status,
    requestId: null,
    details: {},
    request: { method: "patch", path },
    serverMessage: code,
  });
}

/** The server's error envelope, or a client code when there is none. */
function failure(status: number, body: string, requestId: string | null, path: string): ApiError {
  try {
    const parsed: unknown = JSON.parse(body);
    if (typeof parsed === "object" && parsed !== null && "error" in parsed) {
      const error = parsed.error;
      if (typeof error === "object" && error !== null && "code" in error) {
        const code = error.code;
        if (typeof code === "string" && /^[A-Z0-9_]+$/.test(code)) {
          return new ApiError({
            code: code as ErrorCode,
            status,
            requestId,
            details: {},
            request: { method: "patch", path },
            serverMessage: code,
          });
        }
      }
    }
  } catch {
    // Not JSON: a proxy answered.
  }
  return clientError(
    status === 0 ? "CLIENT_NETWORK_ERROR" : "CLIENT_UNEXPECTED_RESPONSE",
    status,
    path,
  );
}

function offsetOf(value: string | null): number | null {
  if (value === null || !/^\d+$/.test(value)) {
    return null;
  }
  return Number(value);
}

export async function createUpload(target: TusTarget, signal: AbortSignal): Promise<Created> {
  const url = absolute(target.createUrl);
  const response = await fetch(url, {
    method: "POST",
    credentials: "include",
    signal,
    headers: {
      "Tus-Resumable": TUS_VERSION,
      "Upload-Length": String(target.size),
      "Upload-Metadata": metadata(target),
      [CSRF_HEADER]: csrf(),
    },
  });
  if (response.status !== 201) {
    throw failure(
      response.status,
      await response.text(),
      response.headers.get("X-Request-Id"),
      target.createUrl,
    );
  }
  const location = response.headers.get("Location");
  if (location === null) {
    throw clientError("CLIENT_UNEXPECTED_RESPONSE", response.status, target.createUrl);
  }
  return {
    // The server answers with an absolute URL built from its public base URL.
    uploadUrl: absolute(new URL(location, window.location.href).pathname),
    offset: offsetOf(response.headers.get("Upload-Offset")) ?? 0,
  };
}

/** The authoritative offset of an upload, after an interruption. */
export async function readOffset(uploadUrl: string, signal: AbortSignal): Promise<number> {
  const response = await fetch(uploadUrl, {
    method: "HEAD",
    credentials: "include",
    signal,
    headers: { "Tus-Resumable": TUS_VERSION },
  });
  const offset = offsetOf(response.headers.get("Upload-Offset"));
  if (!response.ok || offset === null) {
    throw failure(response.status, "", response.headers.get("X-Request-Id"), uploadUrl);
  }
  return offset;
}

export async function terminate(uploadUrl: string): Promise<void> {
  try {
    await fetch(uploadUrl, {
      method: "DELETE",
      credentials: "include",
      headers: { "Tus-Resumable": TUS_VERSION, [CSRF_HEADER]: csrf() },
    });
  } catch {
    // The server expires abandoned uploads on its own.
  }
}

export interface ChunkResult {
  /** The offset the server reports as durable. */
  offset: number;
}

export class ChunkError extends Error {
  constructor(
    readonly error: ApiError,
    /** The true offset when the server answered `409 UPLOAD_OFFSET_MISMATCH`. */
    readonly offset: number | null,
    readonly retryAfterSeconds: number | null,
  ) {
    super(error.code);
  }
}

/** Sends `chunk` from `offset`; `onProgress` gets the bytes of this chunk sent so far. */
export function sendChunk(
  uploadUrl: string,
  offset: number,
  chunk: Blob,
  signal: AbortSignal,
  onProgress: (sent: number) => void,
): Promise<ChunkResult> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("PATCH", uploadUrl);
    xhr.withCredentials = true;
    xhr.setRequestHeader("Tus-Resumable", TUS_VERSION);
    xhr.setRequestHeader("Upload-Offset", String(offset));
    xhr.setRequestHeader("Content-Type", OCTETS);
    xhr.setRequestHeader(CSRF_HEADER, csrf());
    const abort = () => {
      xhr.abort();
    };
    signal.addEventListener("abort", abort, { once: true });
    xhr.upload.onprogress = (event) => {
      onProgress(event.loaded);
    };
    xhr.onload = () => {
      signal.removeEventListener("abort", abort);
      const reported = offsetOf(xhr.getResponseHeader("Upload-Offset"));
      if (xhr.status === 204 && reported !== null) {
        resolve({ offset: reported });
        return;
      }
      const retryAfter = offsetOf(xhr.getResponseHeader("Retry-After"));
      reject(
        new ChunkError(
          failure(xhr.status, xhr.responseText, xhr.getResponseHeader("X-Request-Id"), uploadUrl),
          xhr.status === 409 ? reported : null,
          retryAfter,
        ),
      );
    };
    xhr.onerror = () => {
      signal.removeEventListener("abort", abort);
      reject(new ChunkError(clientError("CLIENT_NETWORK_ERROR", 0, uploadUrl), null, null));
    };
    xhr.onabort = () => {
      signal.removeEventListener("abort", abort);
      reject(new ChunkError(clientError("CLIENT_ABORTED", 0, uploadUrl), null, null));
    };
    xhr.send(chunk);
  });
}
