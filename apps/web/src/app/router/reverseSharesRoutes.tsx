import { IconInbox } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import type { RouteObject } from "react-router";
import { ReverseSharesPage } from "../../features/reverseShares";
import { AppPageHeader } from "../layouts/AppPageHeader";
import { PATHS } from "./paths";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;

function ReverseSharesRoute() {
  const { t } = useTranslation("reverseShares");
  return (
    <ReverseSharesPage
      header={(actions) => (
        <AppPageHeader icon={<IconInbox {...ICON} />} title={t("pageTitle")} actions={actions} />
      )}
    />
  );
}

export const reverseSharesRoutes: RouteObject[] = [
  { path: PATHS.reverseShares, element: <ReverseSharesRoute /> },
];
