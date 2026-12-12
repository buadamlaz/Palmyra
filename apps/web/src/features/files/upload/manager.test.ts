import { http, HttpResponse } from "msw";
import { describe, expect, test, vi } from "vitest";
import { errorEnvelope } from "../../../test/bootFixtures";
import { server } from "../../../test/server";
import { myFilesBackend, UploadManager } from "./manager";

const SESSION = "019a0000-0000-7000-8000-00000000a001";
const TARGET = { folderId: "d1", label: "My Files / Invoices" };

function decodeMetadata(header: string | null): Record<string, string> {
  return Object.fromEntries(
    (header ?? "").split(",").map((pair) => {
      const [key = "", value = ""] = pair.split(" ");
      const bytes = Uint8Array.from(atob(value), (char) => char.charCodeAt(0));
      return [key, new TextDecoder().decode(bytes)];
    }),
  );
}

interface Seen {
  sessionBody: Record<string, unknown> | null;
  idempotencyKey: string | null;
  create: Headers | null;
  patches: { offset: string | null; bytes: number }[];
  completed: number;
  deleted: number;
}

/** A transfer server with one TUS upload; `onPatch` may answer a chunk itself. */
function transferServer({
  createStatus = 201,
  onPatch,
}: {
  createStatus?: number;
  onPatch?: (offset: number, bytes: number, call: number) => Response | undefined;
} = {}): Seen {
  const seen: Seen = {
    sessionBody: null,
    idempotencyKey: null,
    create: null,
    patches: [],
    completed: 0,
    deleted: 0,
  };
  let stored = 0;
  server.use(
    http.post("*/api/v1/transfers/sessions", async ({ request }) => {
      seen.sessionBody = (await request.json()) as Record<string, unknown>;
      seen.idempotencyKey = request.headers.get("Idempotency-Key");
      const files = seen.sessionBody.files as { clientId: string }[];
      return HttpResponse.json(
        {
          id: SESSION,
          files: files.map((file, index) => ({
            itemId: `item-${String(index)}`,
            clientId: file.clientId,
            protocol: "tus",
            tus: { createUrl: "/api/v1/uploads/tus" },
          })),
        },
        { status: 201 },
      );
    }),
    http.post("*/api/v1/uploads/tus", ({ request }) => {
      seen.create = request.headers;
      if (createStatus !== 201) {
        return errorEnvelope("QUOTA_EXCEEDED", createStatus, "req-create");
      }
      return new HttpResponse(null, {
        status: 201,
        headers: { Location: "http://localhost/api/v1/uploads/tus/u1", "Upload-Offset": "0" },
      });
    }),
    http.patch("*/api/v1/uploads/tus/u1", async ({ request }) => {
      const offset = Number(request.headers.get("Upload-Offset"));
      const bytes = (await request.arrayBuffer()).byteLength;
      seen.patches.push({ offset: request.headers.get("Upload-Offset"), bytes });
      const answered = onPatch?.(offset, bytes, seen.patches.length);
      if (answered !== undefined) {
        return answered;
      }
      stored = offset + bytes;
      return new HttpResponse(null, { status: 204, headers: { "Upload-Offset": String(stored) } });
    }),
    http.post(`*/api/v1/transfers/sessions/${SESSION}/complete`, () => {
      seen.completed += 1;
      // The name was taken in the folder: the file was saved with a suffix.
      return HttpResponse.json({
        id: SESSION,
        files: [{ itemId: "item-0", name: "Rapor ğüş.txt", storedName: "Rapor ğüş (1).txt" }],
      });
    }),
    http.delete(`*/api/v1/transfers/sessions/${SESSION}`, () => {
      seen.deleted += 1;
      return new HttpResponse(null, { status: 204 });
    }),
  );
  return seen;
}

function onlyEntry(manager: UploadManager) {
  const [entry] = manager.getSnapshot().entries;
  if (entry === undefined) {
    throw new Error("no upload entry");
  }
  return entry;
}

describe("UploadManager", () => {
  test("unit_upload_plans_creates_sends_and_completes_one_file", async () => {
    const seen = transferServer();
    const manager = new UploadManager(myFilesBackend);
    const landed = vi.fn();
    manager.onFilesLanded(landed);
    const renamed = vi.fn();
    manager.onFilesRenamed(renamed);
    const file = new File(["hello palmyra"], "Rapor ğüş.txt", { type: "text/plain" });

    await manager.add([file], TARGET);
    await vi.waitFor(() => {
      expect(onlyEntry(manager).state).toBe("done");
    });
    await vi.waitFor(() => {
      expect(landed).toHaveBeenCalledOnce();
    });

    expect(seen.idempotencyKey).toMatch(/^upload-[0-9a-f]{32}$/);
    expect(seen.sessionBody).toMatchObject({
      target: { kind: "my_files", folderId: "d1" },
      files: [{ name: "Rapor ğüş.txt", sizeBytes: 13, declaredContentType: "text/plain" }],
    });
    expect(seen.create?.get("Tus-Resumable")).toBe("1.0.0");
    expect(seen.create?.get("Upload-Length")).toBe("13");
    expect(decodeMetadata(seen.create?.get("Upload-Metadata") ?? null)).toEqual({
      filename: "Rapor ğüş.txt",
      transferSessionId: SESSION,
      itemId: "item-0",
      filetype: "text/plain",
    });
    expect(seen.patches).toEqual([{ offset: "0", bytes: 13 }]);
    expect(seen.completed).toBe(1);
    expect(onlyEntry(manager).sent).toBe(13);
    expect(renamed).toHaveBeenCalledWith(["Rapor ğüş (1).txt"]);
  });

  test("unit_upload_resumes_from_the_offset_the_server_reports_on_a_mismatch", async () => {
    const seen = transferServer({
      onPatch: (_offset, _bytes, call) =>
        call === 1
          ? new HttpResponse(
              JSON.stringify({
                error: {
                  code: "UPLOAD_OFFSET_MISMATCH",
                  message: "x",
                  requestId: "r",
                  details: {},
                },
              }),
              {
                status: 409,
                headers: { "Upload-Offset": "6", "Content-Type": "application/json" },
              },
            )
          : undefined,
    });
    const manager = new UploadManager(myFilesBackend);
    await manager.add([new File(["0123456789"], "digits.bin")], TARGET);
    await vi.waitFor(() => {
      expect(onlyEntry(manager).state).toBe("done");
    });
    expect(seen.patches).toEqual([
      { offset: "0", bytes: 10 },
      { offset: "6", bytes: 4 },
    ]);
  });

  test("unit_upload_a_refused_file_fails_and_its_empty_batch_is_canceled_on_the_server", async () => {
    const seen = transferServer({ createStatus: 507 });
    const manager = new UploadManager(myFilesBackend);
    await manager.add([new File(["x"], "big.iso")], TARGET);
    await vi.waitFor(() => {
      expect(onlyEntry(manager).state).toBe("error");
    });
    await vi.waitFor(() => {
      expect(seen.deleted).toBe(1);
    });
    expect(seen.completed).toBe(0);
    expect(seen.patches).toEqual([]);
  });

  test("unit_upload_a_planning_failure_marks_every_file_failed", async () => {
    server.use(
      http.post("*/api/v1/transfers/sessions", () =>
        errorEnvelope("QUOTA_EXCEEDED", 507, "req-plan"),
      ),
    );
    const manager = new UploadManager(myFilesBackend);
    await manager.add([new File(["a"], "a.txt"), new File(["b"], "b.txt")], TARGET);
    expect(manager.getSnapshot().entries.map((entry) => entry.state)).toEqual(["error", "error"]);
  });

  test("unit_upload_panel_opens_with_the_target_folder", () => {
    const manager = new UploadManager(myFilesBackend);
    manager.openPanel(TARGET);
    expect(manager.getSnapshot()).toMatchObject({ open: true, target: TARGET });
    manager.closePanel();
    expect(manager.getSnapshot().open).toBe(false);
  });
});
