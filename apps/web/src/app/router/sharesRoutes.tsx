import { IconShare } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { type RouteObject, useNavigate } from "react-router";
import { SharesPage } from "../../features/shares";
import { AppPageHeader } from "../layouts/AppPageHeader";
import { PATHS } from "./paths";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;

function SharesRoute() {
  const { t } = useTranslation("shares");
  const navigate = useNavigate();
  return (
    <SharesPage
      header={(actions) => (
        <AppPageHeader icon={<IconShare {...ICON} />} title={t("pageTitle")} actions={actions} />
      )}
      onCreate={() => {
        // Shares start from a selection in My Files; the page explains that there.
        void navigate(`${PATHS.files}?pick=share`);
      }}
    />
  );
}

export const sharesRoutes: RouteObject[] = [{ path: PATHS.shares, element: <SharesRoute /> }];
