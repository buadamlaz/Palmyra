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

// A visitor without a session gets `401 AUTH_REQUIRED`, which is the answer,
// not a failure: it maps to `null`. Browsers still list that 401 in the
// developer console and no script can hide it. That is accepted on purpose:
// the session cookie is HttpOnly and visitors carry a CSRF cookie too, so the
// client cannot know beforehand, and a status that stays 401 keeps `/auth/me`
// plain HTTP for every other client (no signed-in hint cookie, no session
// state in `/bootstrap`).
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
