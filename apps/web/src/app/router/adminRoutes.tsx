import type { QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { type LoaderFunction, Navigate, type Params, type RouteObject } from "react-router";
import { IconHistory, IconSettings, IconUser, IconUsers } from "@tabler/icons-react";
import { Flex, theme } from "antd";
import { useTranslation } from "react-i18next";
import {
  AdminLayout,
  AdminSettingsPage,
  AuditPage,
  primeAudit,
  primeUser,
  primeUsers,
  UserDetailPage,
  UsersPage,
} from "../../features/admin";
import { qk } from "../../shared/api/query-keys";
import { useBootState } from "../bootstrap/bootState";
import type { Me } from "../bootstrap/queries";
import { adminRoutes } from "../guards/chain";
import { ADMIN_ROLE } from "../guards/RequireAdmin";
import { isLocaleCode } from "../i18n/catalog";
import { AppPageHeader } from "../layouts/AppPageHeader";
import { AppShell } from "../layouts/AppShell";
import { PATHS } from "./paths";
import { queryClientContext } from "./routeContext";

interface PrimeArgs {
  url: URL;
  params: Params;
}

function primeAdminQueries(
  prime: (client: QueryClient, args: PrimeArgs) => Promise<void>,
): LoaderFunction {
  return ({ request, params, context }) => {
    const client = context.get(queryClientContext);
    if (client === null) {
      return null;
    }
    const me = client.getQueryData<Me | null>(qk.me.current());
    if (me?.user.role !== ADMIN_ROLE || me.restriction !== null) {
      return null;
    }
    void prime(client, { url: new URL(request.url), params });
    return null;
  };
}

function useSupportedLocales(): readonly string[] {
  const { bootstrap } = useBootState();
  return useMemo(
    () => bootstrap.supportedLocales.filter(isLocaleCode),
    [bootstrap.supportedLocales],
  );
}

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;
const CRUMB_ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

function UsersRoute() {
  const { t } = useTranslation("admin");
  return (
    <UsersPage
      locales={useSupportedLocales()}
      header={(actions) => (
        <AppPageHeader
          icon={<IconUsers {...ICON} />}
          title={t("sections.users")}
          actions={actions}
        />
      )}
    />
  );
}

function UserDetailRoute() {
  const { t } = useTranslation("admin");
  return (
    <UserDetailPage
      header={(title) => (
        <AppPageHeader
          icon={<IconUser {...ICON} />}
          title={title}
          crumbs={[
            {
              key: "users",
              label: t("sections.users"),
              icon: <IconUsers {...CRUMB_ICON} />,
              to: PATHS.adminUsers,
            },
            { key: "user", label: title },
          ]}
        />
      )}
    />
  );
}

function AuditRoute() {
  const { t } = useTranslation("admin");
  return (
    <AuditPage
      header={<AppPageHeader icon={<IconHistory {...ICON} />} title={t("sections.audit")} />}
    />
  );
}

function SettingsRoute() {
  const { t } = useTranslation("common");
  const { token } = theme.useToken();
  return (
    <Flex vertical gap={token.marginLG}>
      <AppPageHeader icon={<IconSettings {...ICON} />} title={t("nav.settings")} />
      <AdminSettingsPage locales={useSupportedLocales()} />
    </Flex>
  );
}

/** The old split pages open the settings page with their groups expanded. */
function toSettings(groups: string): RouteObject["element"] {
  return <Navigate to={{ pathname: PATHS.adminSettings, hash: groups }} replace />;
}

const adminChildren: RouteObject[] = [
  { index: true, element: <Navigate to={PATHS.adminUsers} replace /> },
  {
    path: "users",
    element: <UsersRoute />,
    loader: primeAdminQueries((client, { url }) => primeUsers(client, url.searchParams)),
  },
  {
    path: "users/:userId",
    element: <UserDetailRoute />,
    loader: primeAdminQueries((client, { params }) =>
      params.userId === undefined ? Promise.resolve() : primeUser(client, params.userId),
    ),
  },
  {
    path: "audit",
    element: <AuditRoute />,
    loader: primeAdminQueries((client, { url }) => primeAudit(client, url.searchParams)),
  },
  { path: "settings", element: <SettingsRoute /> },
  { path: "security", element: toSettings("general,security,storage") },
  { path: "smtp", element: toSettings("email") },
  { path: "providers", element: toSettings("providers") },
];

export const adminAreaRoutes: RouteObject[] = adminRoutes([
  {
    element: <AppShell />,
    children: [{ path: PATHS.admin, element: <AdminLayout />, children: adminChildren }],
  },
]);
