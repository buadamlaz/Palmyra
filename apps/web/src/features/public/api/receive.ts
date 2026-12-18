import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { captchaHeaders, type WithCaptcha } from "../../../shared/captcha/request";
import { ApiError } from "../../../shared/errors";
import { qk } from "../../../shared/api/query-keys";
import type { components } from "../../../shared/api/schema";
import type { UploadBackend } from "../../../shared/upload/engine";

export type StartUploadSession = components["schemas"]["StartUploadSessionRequest"];

const key = qk.public.receive;

/** What an uploader may know about the link; a 404 or 410 means "not available". */
export function usePublicReceive(alias: string) {
  return useQuery({
    queryKey: key(alias),
    queryFn: ({ signal }) =>
      apiFetch("get", "/public/reverse-shares/{alias}", { path: { alias }, signal }),
    retry: false,
    refetchOnWindowFocus: false,
  });
}

/** Opens the upload session: the password and the uploader's details are checked here, once. */
export function useStartUpload(alias: string) {
  return useMutation({
    mutationFn: ({ captcha, ...body }: StartUploadSession & WithCaptcha) =>
      apiFetch("post", "/public/reverse-shares/{alias}/sessions", {
        path: { alias },
        body,
        ...captchaHeaders(captcha),
      }),
  });
}

/** A file of the session is still being stored: the server asks to try again shortly. */
function stillStoring(error: unknown): boolean {
  return error instanceof ApiError && error.code === "TRANSFER_SESSION_STATE_INVALID";
}

/**
 * Ends the session: the owner is notified and the session cookie is dropped.
 * Files that never arrived are given up by the server, so this may run while
 * some failed; only a file being stored at that instant makes it wait.
 */
export function useFinishUpload(alias: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () =>
      apiFetch("post", "/public/reverse-shares/{alias}/sessions/current/complete", {
        path: { alias },
      }),
    retry: (failures, error) => stillStoring(error) && failures < 6,
    retryDelay: (failures) => Math.min(500 * 2 ** failures, 4000),
    onSettled: () => client.invalidateQueries({ queryKey: key(alias) }),
  });
}

/** Uploads into a receive link, under the anonymous upload session cookie. */
export function receiveBackend(alias: string): UploadBackend {
  return {
    plan: ({ files }) =>
      apiFetch("post", "/public/reverse-shares/{alias}/transfers", {
        path: { alias },
        body: {
          files: files.map((file) => ({
            clientId: file.clientId,
            name: file.name,
            sizeBytes: file.sizeBytes,
            ...(file.relativePath === undefined ? {} : { relativePath: file.relativePath }),
          })),
        },
      }),
    // The uploader is never told the names the owner's files were saved under.
    complete: async (id) => {
      await apiFetch("post", "/public/reverse-shares/{alias}/transfers/{id}/complete", {
        path: { alias, id },
      });
      return [];
    },
    // Releases at once the room the batch held on the link; repeating it is harmless.
    cancel: async (id) => {
      await apiFetch("delete", "/public/reverse-shares/{alias}/transfers/{id}", {
        path: { alias, id },
      });
    },
  };
}

/** The file's extension as the server compares it: lowercase, without the dot. */
export function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? "" : name.slice(dot + 1).toLowerCase();
}
