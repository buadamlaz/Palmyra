import {
  type QueryClient,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { resolveApiUrl } from "../../../shared/api/basePath";
import { publicAppUrl } from "../../../shared/api/publicOrigin";
import { qk } from "../../../shared/api/query-keys";
import type { components } from "../../../shared/api/schema";

export type ShareSummary = components["schemas"]["ShareSummary"];
export type ShareDetail = components["schemas"]["ShareDetail"];
export type ShareState = components["schemas"]["ShareState"];
export type CreateShareRequest = components["schemas"]["CreateShareRequest"];
export type UpdateShareRequest = components["schemas"]["UpdateShareRequest"];
export type ShareItem = components["schemas"]["ShareItem"];

/**
 * Where the owner downloads shared items from their own files: one file as
 * itself, a folder or several items as one ZIP. Owner downloads never count
 * against the share's download limit.
 */
export function shareItemsDownloadUrl(items: readonly ShareItem[]): string {
  const [only] = items;
  if (items.length === 1 && only?.kind === "file") {
    return resolveApiUrl(`/api/v1/files/${encodeURIComponent(only.targetId)}/content`);
  }
  const query = new URLSearchParams();
  const files = items.filter((item) => item.kind === "file").map((item) => item.targetId);
  const folders = items.filter((item) => item.kind === "folder").map((item) => item.targetId);
  if (files.length > 0) {
    query.set("files", files.join(","));
  }
  if (folders.length > 0) {
    query.set("folders", folders.join(","));
  }
  return resolveApiUrl(`/api/v1/files/archive?${query.toString()}`);
}

const PAGE_SIZE = 200;

/** The public address of a share: `/s/{alias}` on the public address, else under this page's base path. */
export function shareUrl(alias: string): string {
  return publicAppUrl(`/s/${encodeURIComponent(alias)}`);
}

export function useShares() {
  return useInfiniteQuery({
    queryKey: qk.shares.list(),
    queryFn: ({ pageParam, signal }) =>
      apiFetch("get", "/shares", {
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

export function useShare(id: string | null) {
  return useQuery({
    queryKey: qk.shares.detail(id ?? ""),
    queryFn: ({ signal }) => apiFetch("get", "/shares/{id}", { path: { id: id ?? "" }, signal }),
    enabled: id !== null,
  });
}

/** The policy the server enforces on links: password length and maximum lifetime. */
export function useLinkPolicy(enabled = true) {
  return useQuery({
    queryKey: qk.me.effectiveSettings(),
    queryFn: ({ signal }) => apiFetch("get", "/settings/effective", { signal }),
    refetchOnWindowFocus: false,
    enabled,
  });
}

/** Share lists, details and recent shares, and the overview figures. */
function refresh(client: QueryClient) {
  return Promise.all([
    client.invalidateQueries({ queryKey: qk.shares.all() }),
    client.invalidateQueries({ queryKey: qk.me.overview() }),
  ]);
}

export function useCreateShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: CreateShareRequest) => apiFetch("post", "/shares", { body }),
    onSuccess: () => refresh(client),
  });
}

export function useUpdateShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id: string; body: UpdateShareRequest }) =>
      apiFetch("patch", "/shares/{id}", { path: { id }, body }),
    onSuccess: () => refresh(client),
  });
}

export function useSetSharePassword() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, password }: { id: string; password: string | null }) =>
      password === null
        ? apiFetch("delete", "/shares/{id}/password", { path: { id } })
        : apiFetch("put", "/shares/{id}/password", { path: { id }, body: { password } }),
    onSuccess: () => refresh(client),
  });
}

export function useDeleteShare() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => apiFetch("delete", "/shares/{id}", { path: { id } }),
    onSuccess: () => refresh(client),
  });
}

export function useRemoveShareItem() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, itemId }: { id: string; itemId: string }) =>
      apiFetch("delete", "/shares/{id}/items/{itemId}", { path: { id, itemId } }),
    onSuccess: () => refresh(client),
  });
}

export type ShareRecipientView = components["schemas"]["ShareRecipientView"];

export function useAddShareRecipients() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, emails }: { id: string; emails: string[] }) =>
      apiFetch("post", "/shares/{id}/recipients", {
        path: { id },
        body: { emails, notify: true },
      }),
    // A mail limit lasts minutes; the error is shown at once instead of a retry.
    retry: false,
    onSuccess: () => refresh(client),
  });
}

export function useNotifyShareRecipient() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, recipientId }: { id: string; recipientId: string }) =>
      apiFetch("post", "/shares/{id}/recipients/{recipientId}/notify", {
        path: { id, recipientId },
      }),
    retry: false,
    onSuccess: () => refresh(client),
  });
}

export function useRemoveShareRecipient() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, recipientId }: { id: string; recipientId: string }) =>
      apiFetch("delete", "/shares/{id}/recipients/{recipientId}", {
        path: { id, recipientId },
      }),
    onSuccess: () => refresh(client),
  });
}

export function useRecentShares(limit: number) {
  return useQuery({
    queryKey: qk.shares.recent(limit),
    queryFn: ({ signal }) =>
      apiFetch("get", "/shares", { query: { limit, sort: "createdAt:desc" }, signal }),
  });
}
