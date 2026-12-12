import { apiFetch } from "../../../shared/api/apiFetch";
import { type UploadBackend, UploadManager } from "../../../shared/upload/engine";

export {
  CHUNK_BYTES,
  type EntryState,
  isActive,
  type UploadEntry,
  UploadManager,
  type UploadSnapshot,
  type UploadTarget,
} from "../../../shared/upload/engine";

/** Transfers into My Files, under the signed-in user's session. */
export const myFilesBackend: UploadBackend = {
  plan: ({ batchId, target, files }) =>
    apiFetch("post", "/transfers/sessions", {
      headers: { "Idempotency-Key": `upload-${batchId}` },
      body: {
        target: { kind: "my_files", folderId: target.folderId },
        files: files.map((file) => ({ ...file })),
      },
    }),
  complete: async (sessionId) => {
    const session = await apiFetch("post", "/transfers/sessions/{id}/complete", {
      path: { id: sessionId },
    });
    return session.files.flatMap((file) => {
      const stored = file.storedName ?? file.name;
      return stored === file.name ? [] : [stored];
    });
  },
  cancel: async (sessionId) => {
    await apiFetch("delete", "/transfers/sessions/{id}", { path: { id: sessionId } });
  },
};

export const uploads = new UploadManager(myFilesBackend);
