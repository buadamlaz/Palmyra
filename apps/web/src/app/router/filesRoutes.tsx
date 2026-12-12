import { IconFolderOpen } from "@tabler/icons-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { RouteObject } from "react-router";
import { FilesPage } from "../../features/files";
import { type ShareableItem, ShareFormModal } from "../../features/shares";
import { AppPageHeader } from "../layouts/AppPageHeader";
import { PATHS } from "./paths";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;

function FilesRoute() {
  const { t } = useTranslation("files");
  // Features never import each other: the share dialog is joined here.
  const [sharing, setSharing] = useState<{
    items: readonly ShareableItem[];
    clearSelection: () => void;
  } | null>(null);
  return (
    <>
      <FilesPage
        header={(actions, crumbs) => (
          <AppPageHeader
            icon={<IconFolderOpen {...ICON} />}
            title={t("pageTitle")}
            crumbs={crumbs}
            actions={actions}
          />
        )}
        onShare={(items, clearSelection) => {
          setSharing({
            items: items.map((item) => ({
              id: item.id,
              kind: item.kind,
              name: item.name,
              sizeBytes: item.kind === "folder" ? item.totalBytes : item.sizeBytes,
            })),
            clearSelection,
          });
        }}
      />
      {sharing === null ? null : (
        <ShareFormModal
          mode="create"
          items={sharing.items}
          onCreated={sharing.clearSelection}
          onClose={() => {
            setSharing(null);
          }}
        />
      )}
    </>
  );
}

export const filesRoutes: RouteObject[] = [{ path: PATHS.files, element: <FilesRoute /> }];
