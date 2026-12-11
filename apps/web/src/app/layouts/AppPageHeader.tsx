import { IconLayoutDashboard } from "@tabler/icons-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { type PageCrumb, PageHeader } from "../../shared/ui/PageHeader";
import { PATHS } from "../router/paths";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;

interface AppPageHeaderProps {
  icon: ReactNode;
  title: string;
  crumbs?: readonly PageCrumb[];
  actions?: ReactNode;
}

/** A page header whose breadcrumb starts at the dashboard, as in Palmr v3. */
export function AppPageHeader({ icon, title, crumbs, actions }: AppPageHeaderProps) {
  const { t } = useTranslation("common");
  return (
    <PageHeader
      icon={icon}
      title={title}
      actions={actions}
      {...(crumbs === undefined ? {} : { crumbs })}
      home={{
        label: t("nav.overview"),
        icon: <IconLayoutDashboard {...ICON} />,
        to: PATHS.overview,
      }}
    />
  );
}
