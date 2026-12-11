import { IconFolderOpen } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import type { RouteObject } from "react-router";
import { FilesPage } from "../../features/files";
import { AppPageHeader } from "../layouts/AppPageHeader";
import { PATHS } from "./paths";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;

function FilesRoute() {
  const { t } = useTranslation("files");
  return (
    <FilesPage
      header={(actions, crumbs) => (
        <AppPageHeader
          icon={<IconFolderOpen {...ICON} />}
          title={t("pageTitle")}
          crumbs={crumbs}
          actions={actions}
        />
      )}
    />
  );
}

export const filesRoutes: RouteObject[] = [{ path: PATHS.files, element: <FilesRoute /> }];
