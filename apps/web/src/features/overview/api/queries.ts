import { useQuery } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { qk } from "../../../shared/api/query-keys";

export function useUsage() {
  return useQuery({
    queryKey: qk.me.usage(),
    queryFn: ({ signal }) => apiFetch("get", "/profile/usage", { signal }),
  });
}

/**
 * The server disk behind the instance, as Palmr v3's dashboard showed it.
 * Only administrators may read it; for anyone else the query stays off.
 */
export function useServerDisk(enabled: boolean) {
  return useQuery({
    queryKey: qk.admin.storage(),
    queryFn: ({ signal }) => apiFetch("get", "/admin/storage", { signal }),
    enabled,
    staleTime: 60_000,
    refetchInterval: enabled ? 5 * 60_000 : false,
  });
}

export function useOverview() {
  return useQuery({
    queryKey: qk.me.overview(),
    queryFn: ({ signal }) => apiFetch("get", "/profile/overview", { signal }),
  });
}
