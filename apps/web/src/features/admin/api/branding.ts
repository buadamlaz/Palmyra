import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiFetch, apiSendRaw } from "../../../shared/api/apiFetch";
import { bumpBrandingRevision } from "../../../shared/api/brandingRevision";
import { qk } from "../../../shared/api/query-keys";
import type { components } from "../../../shared/api/schema";

export type AdminBranding = components["schemas"]["AdminBranding"];
type AdminSettings = components["schemas"]["AdminSettings"];

/** The instance logo, also served as the favicon. */
export const LOGO_ROUTE = "/admin/branding/logo";
/** Where the effective logo is served, for the preview before the branding state is known. */
export const LOGO_PREVIEW_URL = "/api/v1/public/branding/logo";
/** The link-card picture. */
export const COVER_ROUTE = "/admin/branding/cover";
export const COVER_PREVIEW_URL = "/api/v1/public/branding/cover";
export const LOGO_MEDIA_TYPES = ["image/png", "image/jpeg", "image/webp"] as const;
export const LOGO_MAX_BYTES = 1024 * 1024;
/** The server's canvas bounds: each side from 16 to 2048 pixels. */
export const LOGO_MIN_PIXELS = 16;
export const LOGO_MAX_PIXELS = 2048;

export type LogoProblem =
  | { kind: "type" }
  | { kind: "empty" }
  | { kind: "size"; maxBytes: number }
  | { kind: "unreadable" }
  | { kind: "typeMismatch"; detected: string }
  | { kind: "dimensions"; width: number; height: number; min: number; max: number };

/** The checks that need no decoding: an accepted image type within the size limit. */
export function logoProblemOf(file: Pick<File, "type" | "size">): LogoProblem | null {
  if (!(LOGO_MEDIA_TYPES as readonly string[]).includes(file.type)) {
    return { kind: "type" };
  }
  if (file.size === 0) {
    return { kind: "empty" };
  }
  return file.size > LOGO_MAX_BYTES ? { kind: "size", maxBytes: LOGO_MAX_BYTES } : null;
}

/** The server's canvas rule, checked before the upload. */
export function dimensionProblemOf(width: number, height: number): LogoProblem | null {
  const fits = (side: number) => side >= LOGO_MIN_PIXELS && side <= LOGO_MAX_PIXELS;
  return fits(width) && fits(height)
    ? null
    : { kind: "dimensions", width, height, min: LOGO_MIN_PIXELS, max: LOGO_MAX_PIXELS };
}

/**
 * The image's size in pixels, `"unreadable"` when the browser cannot decode
 * it, or `null` where this browser cannot tell (the server checks again).
 */
export async function readImageSize(
  file: Blob,
): Promise<{ width: number; height: number } | "unreadable" | null> {
  if (typeof createImageBitmap !== "function") {
    return null;
  }
  try {
    const bitmap = await createImageBitmap(file);
    const size = { width: bitmap.width, height: bitmap.height };
    bitmap.close();
    return size;
  } catch {
    return "unreadable";
  }
}

/**
 * Groups the full settings read hands to their own caches, so the forms shown
 * beside the logo do not ask for the same values again. SMTP stays out: its
 * cache is kept only while its form is open.
 */
const SEEDED_GROUPS = ["general", "seo", "network", "security", "quotas", "public-links"] as const;

function seedGroups(client: QueryClient, all: Partial<AdminSettings>) {
  for (const group of SEEDED_GROUPS) {
    const value = all[group];
    // A cached group may be newer (just saved); it is never overwritten.
    if (value !== undefined && client.getQueryData(qk.admin.settings(group)) === undefined) {
      client.setQueryData(qk.admin.settings(group), value);
    }
  }
}

export function useBranding() {
  const client = useQueryClient();
  return useQuery({
    queryKey: qk.admin.branding(),
    queryFn: async ({ signal }) => {
      const all = await apiFetch("get", "/admin/settings", { signal });
      seedGroups(client, all);
      return all.branding;
    },
  });
}

// The sidebar, the sign-in pages and the tab icon read the logo through the
// bootstrap; the revision makes the browser fetch the new image at once.
function refreshBranding(client: QueryClient, branding: AdminBranding) {
  client.setQueryData(qk.admin.branding(), branding);
  bumpBrandingRevision();
  return client.invalidateQueries({ queryKey: qk.bootstrap(), exact: true });
}

function useUploadPicture(name: "logo" | "cover", route: typeof LOGO_ROUTE | typeof COVER_ROUTE) {
  const client = useQueryClient();
  return useMutation({
    mutationKey: ["admin", "branding", name, "upload"],
    // The generated client sends JSON only; the routes take the raw image.
    mutationFn: async (file: Blob) => (await apiSendRaw("put", route, file)) as AdminBranding,
    gcTime: 0,
    retry: false,
    onSuccess: (branding) => refreshBranding(client, branding),
  });
}

function useResetPicture(name: "logo" | "cover", route: typeof LOGO_ROUTE | typeof COVER_ROUTE) {
  const client = useQueryClient();
  return useMutation({
    mutationKey: ["admin", "branding", name, "reset"],
    mutationFn: () => apiFetch("delete", route),
    retry: false,
    onSuccess: (branding) => refreshBranding(client, branding),
  });
}

export const useUploadLogo = () => useUploadPicture("logo", LOGO_ROUTE);
export const useResetLogo = () => useResetPicture("logo", LOGO_ROUTE);
export const useUploadCover = () => useUploadPicture("cover", COVER_ROUTE);
export const useResetCover = () => useResetPicture("cover", COVER_ROUTE);
