import {
  IconFolder,
  IconHistory,
  IconInbox,
  IconLayoutDashboard,
  IconSettings,
  IconShare,
  IconUsers,
} from "@tabler/icons-react";
import type { ReactNode } from "react";
import { PATHS } from "../../router/paths";

export type NavigationRole = "admin" | "user";
export type NavigationSection = "main" | "admin";

export interface NavigationEntry {
  key: string;
  path: string;
  /** A translation key, namespace-qualified (`common:nav.overview`). */
  labelKey: string;
  icon: ReactNode;
  order: number;
  section: NavigationSection;
  requiredRole?: NavigationRole;
  bottomBar?: boolean;
}

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

// A concept is listed here only once its feature and route exist, so the menu
// never links to a destination the product cannot serve.
export const NAV_ENTRIES: readonly NavigationEntry[] = [
  {
    key: "overview",
    path: PATHS.overview,
    labelKey: "common:nav.overview",
    icon: <IconLayoutDashboard {...ICON} />,
    order: 10,
    section: "main",
    bottomBar: true,
  },
  {
    key: "files",
    path: PATHS.files,
    labelKey: "files:pageTitle",
    icon: <IconFolder {...ICON} />,
    order: 20,
    section: "main",
    bottomBar: true,
  },
  {
    key: "shares",
    path: PATHS.shares,
    labelKey: "shares:pageTitle",
    icon: <IconShare {...ICON} />,
    order: 30,
    section: "main",
    bottomBar: true,
  },
  {
    key: "reverse-shares",
    path: PATHS.reverseShares,
    labelKey: "reverseShares:pageTitle",
    icon: <IconInbox {...ICON} />,
    order: 40,
    section: "main",
  },
  {
    key: "admin-settings",
    path: PATHS.adminSettings,
    labelKey: "common:nav.settings",
    icon: <IconSettings {...ICON} />,
    order: 60,
    section: "admin",
    requiredRole: "admin",
  },
  {
    key: "admin-users",
    path: PATHS.adminUsers,
    labelKey: "admin:sections.users",
    icon: <IconUsers {...ICON} />,
    order: 70,
    section: "admin",
    requiredRole: "admin",
  },
  {
    key: "admin-audit",
    path: PATHS.adminAudit,
    labelKey: "admin:sections.audit",
    icon: <IconHistory {...ICON} />,
    order: 80,
    section: "admin",
    requiredRole: "admin",
  },
];

// The role is presentation only; it always comes from `/auth/me` and the server
// remains the authority on every request.
export function visibleNavigation(
  entries: readonly NavigationEntry[],
  role: string | undefined,
): NavigationEntry[] {
  return entries
    .filter((entry) => entry.requiredRole === undefined || entry.requiredRole === role)
    .sort((left, right) => left.order - right.order);
}

export function selectedNavigationKey(
  entries: readonly NavigationEntry[],
  pathname: string,
): string | null {
  let selected: NavigationEntry | null = null;
  for (const entry of entries) {
    if (pathname !== entry.path && !pathname.startsWith(`${entry.path}/`)) {
      continue;
    }
    if (selected === null || entry.path.length > selected.path.length) {
      selected = entry;
    }
  }
  return selected?.key ?? null;
}
