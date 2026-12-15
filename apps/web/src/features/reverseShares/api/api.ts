import {
  type QueryClient,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { API_PREFIX, resolveApiUrl } from "../../../shared/api/basePath";
import { localAppUrl, publicAppUrl } from "../../../shared/api/publicOrigin";
import { qk } from "../../../shared/api/query-keys";
import type { components } from "../../../shared/api/schema";
import { randomKey } from "../../../shared/random";

export type ReverseShare = components["schemas"]["ReverseShareView"];
export type ReverseShareState = components["schemas"]["ReverseShareState"];
export type FieldPolicy = components["schemas"]["FieldPolicy"];
export type ReverseShareLayout = components["schemas"]["ReverseShareLayout"];
export type ReceivedFile = components["schemas"]["ReceivedFileView"];
export type CreateReverseShareRequest = components["schemas"]["CreateReverseShareRequest"];
export type UpdateReverseShareRequest = components["schemas"]["UpdateReverseShareRequest"];

const PAGE_SIZE = 200;

/** The public upload address of a link: `/r/{alias}` on the public address, else under this page's base path. */
export function receiveUrl(alias: string): string {
  return publicAppUrl(`/r/${encodeURIComponent(alias)}`);
}

/** The upload page as its owner opens it: on the address they are using now. */
export function receivePageUrl(alias: string): string {
  return localAppUrl(`/r/${encodeURIComponent(alias)}`);
}

/** Where a received file is downloaded; the server always sends an attachment. */
export function receivedContentUrl(id: string): string {
  return resolveApiUrl(`${API_PREFIX}/received-files/${encodeURIComponent(id)}/content`);
}

/** Every file of a link as one ZIP, streamed by the server. */
export function receivedArchiveUrl(id: string): string {
  return resolveApiUrl(`${API_PREFIX}/reverse-shares/${encodeURIComponent(id)}/archive`);
}

/** Starts a download through a temporary anchor, so the browser streams it to disk. */
export function startDownload(url: string) {
  const link = document.createElement("a");
  link.href = url;
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}

export function useReverseShares() {
  return useInfiniteQuery({
    queryKey: qk.reverseShares.list(),
    queryFn: ({ pageParam, signal }) =>
      apiFetch("get", "/reverse-shares", {
        query: {
          sort: "createdAt:desc",
          limit: PAGE_SIZE,
          ...(pageParam === null ? {} : { cursor: pageParam }),
        },
        signal,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.nextCursor,
  });
}

export function useReverseShare(id: string | null) {
  return useQuery({
    queryKey: qk.reverseShares.detail(id ?? ""),
    queryFn: ({ signal }) =>
      apiFetch("get", "/reverse-shares/{id}", { path: { id: id ?? "" }, signal }),
    enabled: id !== null,
  });
}

export function useReceivedFiles(id: string | null) {
  return useQuery({
    queryKey: qk.reverseShares.files(id ?? ""),
    queryFn: ({ signal }) =>
      apiFetch("get", "/reverse-shares/{id}/files", { path: { id: id ?? "" }, signal }),
    enabled: id !== null,
  });
}

/** What the server enforces: password length, link lifetime, defaults, SMTP. */
export function useLinkPolicy(enabled = true) {
  return useQuery({
    queryKey: qk.me.effectiveSettings(),
    queryFn: ({ signal }) => apiFetch("get", "/settings/effective", { signal }),
    refetchOnWindowFocus: false,
    enabled,
  });
}

/** Receive links and their files, and the overview figures. */
function refresh(client: QueryClient) {
  return Promise.all([
    client.invalidateQueries({ queryKey: qk.reverseShares.all() }),
    client.invalidateQueries({ queryKey: qk.me.overview() }),
  ]);
}

/** After received files are removed: the storage they used is freed too. */
function refreshWithUsage(client: QueryClient) {
  return Promise.all([refresh(client), client.invalidateQueries({ queryKey: qk.me.usage() })]);
}

export function useCreateReverseShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: CreateReverseShareRequest) =>
      apiFetch("post", "/reverse-shares", {
        headers: { "Idempotency-Key": randomKey() },
        body,
      }),
    onSuccess: () => refresh(client),
  });
}

export function useUpdateReverseShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id: string; body: UpdateReverseShareRequest }) =>
      apiFetch("patch", "/reverse-shares/{id}", { path: { id }, body }),
    onSuccess: () => refresh(client),
  });
}

export function useSetReverseSharePassword() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, password }: { id: string; password: string | null }) =>
      password === null
        ? apiFetch("delete", "/reverse-shares/{id}/password", { path: { id } })
        : apiFetch("put", "/reverse-shares/{id}/password", { path: { id }, body: { password } }),
    onSuccess: () => refresh(client),
  });
}

export function useDeleteReverseShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => apiFetch("delete", "/reverse-shares/{id}", { path: { id } }),
    onSuccess: () => refreshWithUsage(client),
  });
}

export function useDeleteReceivedFile() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => apiFetch("delete", "/received-files/{id}", { path: { id } }),
    onSuccess: () => refreshWithUsage(client),
  });
}

/** Moves a received file to the My Files root, in the folder tree it was uploaded in. */
export function useMoveReceivedFile() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      apiFetch("post", "/received-files/{id}/move", { path: { id }, body: { folderId: null } }),
    onSuccess: () =>
      Promise.all([
        refreshWithUsage(client),
        client.invalidateQueries({ queryKey: qk.files.all() }),
      ]),
  });
}

/** Moves every received file of a link to the My Files root, each in its uploaded folder tree. */
export function useMoveAllReceivedFiles() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      apiFetch("post", "/reverse-shares/{id}/received/move", {
        path: { id },
        body: { folderId: null },
      }),
    onSuccess: () =>
      Promise.all([
        refreshWithUsage(client),
        client.invalidateQueries({ queryKey: qk.files.all() }),
      ]),
  });
}

export type ReverseShareInviteView = components["schemas"]["ReverseShareInviteView"];

export function useReverseShareInvites(id: string | null) {
  return useQuery({
    queryKey: qk.reverseShares.invites(id ?? ""),
    queryFn: ({ signal }) =>
      apiFetch("get", "/reverse-shares/{id}/invites", { path: { id: id ?? "" }, signal }),
    enabled: id !== null,
  });
}

function refreshInvites(client: QueryClient, id: string) {
  return client.invalidateQueries({ queryKey: qk.reverseShares.invites(id) });
}

export function useInviteToReverseShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, emails }: { id: string; emails: string[] }) =>
      apiFetch("post", "/reverse-shares/{id}/invites", { path: { id }, body: { emails } }),
    // A mail limit lasts minutes; the error is shown at once instead of a retry.
    retry: false,
    onSuccess: (_data, { id }) => refreshInvites(client, id),
  });
}

export function useResendReverseShareInvite() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, inviteId }: { id: string; inviteId: string }) =>
      apiFetch("post", "/reverse-shares/{id}/invites/{inviteId}/resend", {
        path: { id, inviteId },
      }),
    retry: false,
    onSuccess: (_data, { id }) => refreshInvites(client, id),
  });
}

export function useDeleteReverseShareInvite() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, inviteId }: { id: string; inviteId: string }) =>
      apiFetch("delete", "/reverse-shares/{id}/invites/{inviteId}", { path: { id, inviteId } }),
    onSuccess: (_data, { id }) => refreshInvites(client, id),
  });
}
