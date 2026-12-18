import type { QueryKey } from "@tanstack/react-query";

export type AdminSettingsGroup =
  "general" | "security" | "quotas" | "public-links" | "smtp" | "network" | "seo" | "captcha";

export type ListParams = Readonly<Record<string, string | number | null>>;

export const qk = {
  bootstrap: () => ["bootstrap"] as const,

  me: {
    all: () => ["me"] as const,
    current: () => ["me", "current"] as const,
    profile: () => ["me", "profile"] as const,
    preferences: () => ["me", "preferences"] as const,
    usage: () => ["me", "usage"] as const,
    overview: () => ["me", "overview"] as const,
    sessions: () => ["me", "sessions"] as const,
    effectiveSettings: () => ["me", "effective-settings"] as const,
    twoFactor: () => ["me", "two-factor"] as const,
    trustedDevices: () => ["me", "trusted-devices"] as const,
    identityLinks: () => ["me", "identity-links"] as const,
  },

  admin: {
    all: () => ["admin"] as const,
    usersAll: () => ["admin", "users"] as const,
    users: (params: ListParams) => ["admin", "users", params] as const,
    userAll: () => ["admin", "user"] as const,
    user: (id: string) => ["admin", "user", id] as const,
    userSessions: (id: string) => ["admin", "user", id, "sessions"] as const,
    userDeletion: (id: string) => ["admin", "user", id, "deletion-impact"] as const,
    invitesAll: () => ["admin", "invites"] as const,
    invites: (params: ListParams) => ["admin", "invites", params] as const,
    audit: (params: ListParams) => ["admin", "audit", params] as const,
    settings: (group: AdminSettingsGroup) => ["admin", "settings", group] as const,
    branding: () => ["admin", "branding"] as const,
    providers: () => ["admin", "providers"] as const,
    providerPresets: () => ["admin", "provider-presets"] as const,
    passwordLogin: () => ["admin", "password-login"] as const,
    storage: () => ["admin", "storage"] as const,
    backups: () => ["admin", "backups"] as const,
  },

  shares: {
    all: () => ["shares"] as const,
    list: () => ["shares", "list"] as const,
    detail: (id: string) => ["shares", "detail", id] as const,
    recent: (limit: number) => ["shares", "recent", limit] as const,
  },

  reverseShares: {
    all: () => ["reverse-shares"] as const,
    list: () => ["reverse-shares", "list"] as const,
    detail: (id: string) => ["reverse-shares", "detail", id] as const,
    files: (id: string) => ["reverse-shares", "files", id] as const,
    invites: (id: string) => ["reverse-shares", "invites", id] as const,
  },

  files: {
    all: () => ["files"] as const,
    browse: (folderId: string | null, sort: string) =>
      ["files", "browse", folderId ?? "root", sort] as const,
    search: (query: string, sort: string) => ["files", "search", query, sort] as const,
    folder: (id: string) => ["files", "folder", id] as const,
    tree: () => ["files", "tree"] as const,
    recent: (limit: number) => ["files", "recent", limit] as const,
    impact: (fileIds: readonly string[], folderIds: readonly string[]) =>
      ["files", "impact", [...fileIds], [...folderIds]] as const,
  },

  public: {
    all: () => ["public"] as const,
    invite: (instance: string) => ["public", "invite", instance] as const,
    passwordReset: (instance: string) => ["public", "password-reset", instance] as const,
    /** Everything a visitor of one share link has loaded. */
    share: (alias: string) => ["public", "share", alias] as const,
    shareMeta: (alias: string) => ["public", "share", alias, "meta"] as const,
    shareItems: (alias: string, folder: string | null) =>
      ["public", "share", alias, "items", folder ?? "root"] as const,
    shareOpenGrant: (alias: string) => ["public", "share", alias, "open-grant"] as const,
    receive: (alias: string) => ["public", "receive", alias] as const,
  },
} as const;

const PUBLIC_QUERY_ROOTS: ReadonlySet<unknown> = new Set([qk.bootstrap()[0], qk.public.all()[0]]);

function isCurrentSessionKey(queryKey: QueryKey): boolean {
  const current = qk.me.current();
  return queryKey.length === current.length && current.every((part, i) => queryKey[i] === part);
}

export function isAuthenticatedQueryKey(queryKey: QueryKey): boolean {
  return !PUBLIC_QUERY_ROOTS.has(queryKey[0]) && !isCurrentSessionKey(queryKey);
}
