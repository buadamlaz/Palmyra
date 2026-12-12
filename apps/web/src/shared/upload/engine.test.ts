import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { ApiError } from "../errors";
import { completePause, type PlannedFile, type UploadBackend, UploadManager } from "./engine";
import { ChunkError, createUpload, readOffset, sendChunk } from "./tus";

vi.mock("./tus", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./tus")>();
  return {
    ...actual,
    createUpload: vi.fn(),
    readOffset: vi.fn(),
    sendChunk: vi.fn(),
    terminate: vi.fn(() => Promise.resolve()),
  };
});

const TARGET = { folderId: null, label: "My Files" };
const SESSION = "session-1";

function networkError(): ChunkError {
  return new ChunkError(
    new ApiError({
      code: "CLIENT_NETWORK_ERROR",
      status: 0,
      requestId: null,
      details: {},
      request: { method: "patch", path: "/u" },
      serverMessage: "CLIENT_NETWORK_ERROR",
    }),
    null,
    null,
  );
}

function deferred<T>() {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

type Plan = Awaited<ReturnType<UploadBackend["plan"]>>;

function backend(plan?: () => Promise<Plan>) {
  return {
    plan: vi.fn<UploadBackend["plan"]>(
      plan ??
        (({ files }) =>
          Promise.resolve({
            id: SESSION,
            files: files.map((file, index): PlannedFile => ({
              clientId: file.clientId,
              itemId: `item-${String(index)}`,
              protocol: "tus",
              tus: { createUrl: "/api/v1/uploads/tus" },
            })),
          })),
    ),
    complete: vi.fn<UploadBackend["complete"]>(() => Promise.resolve([])),
    cancel: vi.fn<UploadBackend["cancel"]>(() => Promise.resolve()),
  };
}

function states(manager: UploadManager): string[] {
  return manager.getSnapshot().entries.map((entry) => entry.state);
}

beforeEach(() => {
  vi.mocked(createUpload).mockImplementation((target) =>
    Promise.resolve({ uploadUrl: `/u/${target.itemId}`, offset: 0 }),
  );
  vi.mocked(sendChunk).mockImplementation((_url, offset, chunk) =>
    Promise.resolve({ offset: offset + chunk.size }),
  );
  vi.mocked(readOffset).mockResolvedValue(0);
});

afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("UploadManager engine", () => {
  test("unit_engine_retries_after_backoff_even_when_reading_the_offset_fails_once", async () => {
    vi.useFakeTimers();
    vi.mocked(sendChunk)
      .mockRejectedValueOnce(networkError())
      .mockImplementation((_url, offset, chunk) =>
        Promise.resolve({ offset: offset + chunk.size }),
      );
    // The first offset check after the backoff hits a dropped connection too.
    vi.mocked(readOffset).mockRejectedValueOnce(new TypeError("Failed to fetch"));
    const server = backend();
    const manager = new UploadManager(server);

    await manager.add([new File(["hello"], "a.txt")], TARGET);
    await vi.advanceTimersByTimeAsync(0);
    expect(states(manager)).toEqual(["retrying"]);

    await vi.advanceTimersByTimeAsync(1000);
    expect(states(manager)).toEqual(["retrying"]);
    await vi.advanceTimersByTimeAsync(2000);

    expect(states(manager)).toEqual(["done"]);
    expect(readOffset).toHaveBeenCalledTimes(2);
    expect(sendChunk).toHaveBeenCalledTimes(2);
    expect(server.complete).toHaveBeenCalledOnce();
  });

  test("unit_engine_gives_up_after_the_last_retry", async () => {
    vi.useFakeTimers();
    vi.mocked(sendChunk).mockRejectedValue(networkError());
    const server = backend();
    const manager = new UploadManager(server);

    await manager.add([new File(["hello"], "a.txt")], TARGET);
    await vi.advanceTimersByTimeAsync(120_000);

    expect(states(manager)).toEqual(["error"]);
    // The first attempt and six retries.
    expect(sendChunk).toHaveBeenCalledTimes(7);
    expect(server.complete).not.toHaveBeenCalled();
    expect(server.cancel).toHaveBeenCalledWith(SESSION);
  });

  test("unit_engine_a_row_canceled_while_preparing_stays_canceled", async () => {
    const planned = deferred<Plan>();
    const server = backend(() => planned.promise);
    const manager = new UploadManager(server);

    const adding = manager.add([new File(["a"], "a.txt"), new File(["b"], "b.txt")], TARGET);
    const [first, second] = manager.getSnapshot().entries;
    if (first === undefined || second === undefined) {
      throw new Error("no rows");
    }
    manager.cancel(first.key);
    manager.cancel(second.key);
    planned.resolve({
      id: SESSION,
      files: [first, second].map((entry, index) => ({
        clientId: entry.key,
        itemId: `item-${String(index)}`,
        protocol: "tus",
        tus: { createUrl: "/api/v1/uploads/tus" },
      })),
    });
    await adding;

    expect(states(manager)).toEqual(["canceled", "canceled"]);
    expect(createUpload).not.toHaveBeenCalled();
    expect(server.cancel).toHaveBeenCalledWith(SESSION);
    expect(server.complete).not.toHaveBeenCalled();
  });

  test("unit_engine_a_partly_canceled_batch_sends_the_rest", async () => {
    const planned = deferred<Plan>();
    const server = backend(() => planned.promise);
    const manager = new UploadManager(server);

    const adding = manager.add([new File(["a"], "a.txt"), new File(["b"], "b.txt")], TARGET);
    const [first, second] = manager.getSnapshot().entries;
    if (first === undefined || second === undefined) {
      throw new Error("no rows");
    }
    manager.cancel(first.key);
    planned.resolve({
      id: SESSION,
      files: [first, second].map((entry, index) => ({
        clientId: entry.key,
        itemId: `item-${String(index)}`,
        protocol: "tus",
        tus: { createUrl: "/api/v1/uploads/tus" },
      })),
    });
    await adding;

    await vi.waitFor(() => {
      expect(states(manager)).toEqual(["canceled", "done"]);
    });
    await vi.waitFor(() => {
      expect(server.complete).toHaveBeenCalledOnce();
    });
    expect(createUpload).toHaveBeenCalledOnce();
  });

  test("unit_engine_sends_at_most_three_files_at_a_time", async () => {
    const chunks: { resolve: (value: { offset: number }) => void; size: number }[] = [];
    vi.mocked(sendChunk).mockImplementation(
      (_url, offset, chunk) =>
        new Promise((resolve) => {
          chunks.push({ resolve, size: offset + chunk.size });
        }),
    );
    const server = backend();
    const manager = new UploadManager(server);
    const files = ["1", "2", "3", "4", "5"].map((name) => new File([name], `${name}.txt`));

    await manager.add(files, TARGET);
    await vi.waitFor(() => {
      expect(chunks).toHaveLength(3);
    });
    expect(states(manager)).toEqual(["uploading", "uploading", "uploading", "queued", "queued"]);

    chunks[0]?.resolve({ offset: chunks[0].size });
    await vi.waitFor(() => {
      expect(chunks).toHaveLength(4);
    });
    expect(states(manager)).toEqual(["done", "uploading", "uploading", "uploading", "queued"]);

    for (const chunk of chunks.slice(1)) {
      chunk.resolve({ offset: chunk.size });
    }
    await vi.waitFor(() => {
      expect(chunks).toHaveLength(5);
    });
    chunks[4]?.resolve({ offset: chunks[4].size });
    await vi.waitFor(() => {
      expect(states(manager)).toEqual(["done", "done", "done", "done", "done"]);
    });
    await vi.waitFor(() => {
      expect(server.complete).toHaveBeenCalledOnce();
    });
  });

  test("unit_engine_completing_waits_for_finalizing_with_a_growing_pause", async () => {
    vi.useFakeTimers();
    const finalizing = new ApiError({
      code: "TRANSFER_SESSION_STATE_INVALID",
      status: 409,
      requestId: null,
      details: {},
      request: { method: "post", path: "/complete" },
      serverMessage: "finalizing",
    });
    const server = backend();
    server.complete
      .mockRejectedValueOnce(finalizing)
      .mockRejectedValueOnce(finalizing)
      .mockResolvedValue([]);
    const manager = new UploadManager(server);

    await manager.add([new File(["hello"], "a.txt")], TARGET);
    await vi.advanceTimersByTimeAsync(0);
    expect(server.complete).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(249);
    expect(server.complete).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(server.complete).toHaveBeenCalledTimes(2);
    // The second pause is twice as long.
    await vi.advanceTimersByTimeAsync(499);
    expect(server.complete).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(server.complete).toHaveBeenCalledTimes(3);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(server.complete).toHaveBeenCalledTimes(3);
    expect(completePause(10)).toBe(4000);
  });
});
