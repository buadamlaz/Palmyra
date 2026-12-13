import { queryOptions } from "@tanstack/react-query";
import { apiFetch } from "../../shared/api/apiFetch";
import { qk } from "../../shared/api/query-keys";
import { setPublicUrl } from "../../shared/api/publicOrigin";
import type { components } from "../../shared/api/schema";
import { ApiError } from "../../shared/errors";
import { assertSupportedLocales } from "./localeContract";

export type Bootstrap = components["schemas"]["Bootstrap"];
export type Me = components["schemas"]["MeResponse"];
export type Restriction = NonNullable<Me["restriction"]>;

async function fetchBootstrap(): Promise<Bootstrap> {
  const bootstrap = await apiFetch("get", "/bootstrap");
  assertSupportedLocales(bootstrap.supportedLocales);
  setPublicUrl(bootstrap.publicUrl);
  return bootstrap;
}

async function fetchCurrentSession(): Promise<Me | null> {
  try {
    return await apiFetch("get", "/auth/me");
  } catch (error) {
    if (error instanceof ApiError && error.code === "AUTH_REQUIRED") {
      return null;
    }
    throw error;
  }
}

/**
 * The sign-in providers this page may offer. Once a public address is
 * configured, single sign-on works only there: on a local address the server
 * already sends none and refuses to start one, so nothing is offered.
 */
export function offeredProviders(bootstrap: Bootstrap): Bootstrap["providers"] {
  return bootstrap.accessScope === "local" && bootstrap.publicUrl !== null
    ? []
    : bootstrap.providers;
}

export function bootstrapQueryOptions() {
  return queryOptions({
    queryKey: qk.bootstrap(),
    queryFn: fetchBootstrap,
    staleTime: Infinity,
    gcTime: Infinity,
    refetchOnWindowFocus: false,
  });
}

export function currentSessionQueryOptions() {
  return queryOptions({
    queryKey: qk.me.current(),
    queryFn: fetchCurrentSession,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
  });
}
