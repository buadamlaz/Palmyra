import type { QueryClient } from "@tanstack/react-query";
import { createBrowserRouter, type RouteObject, useRouteError } from "react-router";
import { RecentFilesCard } from "../../features/files";
import { OverviewPage } from "../../features/overview";
import { RecentSharesCard } from "../../features/shares";
import { useBootState } from "../bootstrap/bootState";
import { RouteErrorView } from "../error/RouteErrorBoundary";
import { authenticatedRoutes } from "../guards/chain";
import { AppShell } from "../layouts/AppShell";
import { adminAreaRoutes } from "./adminRoutes";
import { authRoutes } from "./authRoutes";
import { filesRoutes } from "./filesRoutes";
import { resolveBasename } from "./basename";
import { PATHS } from "./paths";
import { publicRoutes } from "./publicRoutes";
import { RootRedirect } from "./RootRedirect";
import { routerContextFor } from "./routeContext";
import { settingsRoutes } from "./settingsRoutes";
import { reverseSharesRoutes } from "./reverseSharesRoutes";
import { sharesRoutes } from "./sharesRoutes";
import { NotFoundPanel } from "./StatusPanel";

function OverviewRoute() {
  const { me } = useBootState();
  return (
    <OverviewPage
      isAdmin={me?.user.role === "admin"}
      recentFiles={<RecentFilesCard />}
      recentShares={<RecentSharesCard />}
    />
  );
}

function RouteErrorElement() {
  return <RouteErrorView error={useRouteError()} />;
}

export const appRoutes: RouteObject[] = [
  {
    errorElement: <RouteErrorElement />,
    children: [
      { path: PATHS.root, element: <RootRedirect /> },
      ...authRoutes,
      ...publicRoutes,
      ...authenticatedRoutes([
        {
          element: <AppShell />,
          children: [
            { path: PATHS.overview, element: <OverviewRoute /> },
            ...filesRoutes,
            ...sharesRoutes,
            ...reverseSharesRoutes,
            ...settingsRoutes,
          ],
        },
      ]),
      ...adminAreaRoutes,
      { path: "*", element: <NotFoundPanel /> },
    ],
  },
];

export function createAppRouter(queryClient: QueryClient, basename: string = resolveBasename()) {
  return createBrowserRouter(appRoutes, {
    basename,
    getContext: routerContextFor(queryClient),
  });
}

export type AppRouter = ReturnType<typeof createAppRouter>;
