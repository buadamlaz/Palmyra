import { useQuery } from "@tanstack/react-query";
import { apiFetch } from "../../../shared/api/apiFetch";
import { qk } from "../../../shared/api/query-keys";

export function useUsage() {
  return useQuery({
    queryKey: qk.me.usage(),
    queryFn: ({ signal }) => apiFetch("get", "/profile/usage", { signal }),
  });
}
