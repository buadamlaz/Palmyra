import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import type { components } from "../../../shared/api/schema";
import type { UploadBackend } from "../../../shared/upload/engine";

export type PublicReceive = components["schemas"]["PublicReverseShare"];
export type StartUploadSession = components["schemas"]["StartUploadSessionRequest"];

const key = (alias: string) => ["public-receive", alias] as const;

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
    mutationFn: (body: StartUploadSession) =>
      apiFetch("post", "/public/reverse-shares/{alias}/sessions", { path: { alias }, body }),
  });
}

/** Ends the session: the owner is notified and the session cookie is dropped. */
export function useFinishUpload(alias: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () =>
      apiFetch("post", "/public/reverse-shares/{alias}/sessions/current/complete", {
        path: { alias },
      }),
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
          })),
        },
      }),
    complete: async (id) => {
      await apiFetch("post", "/public/reverse-shares/{alias}/transfers/{id}/complete", {
        path: { alias, id },
      });
    },
    // The anonymous flow has no cancel route: the server lets an unfinished batch expire.
    cancel: () => Promise.resolve(),
  };
}

/** The file's extension as the server compares it: lowercase, without the dot. */
export function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? "" : name.slice(dot + 1).toLowerCase();
}
