import { Flex, theme, Typography } from "antd";
import { IconLayoutDashboardFilled } from "@tabler/icons-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { QuickAccessCards } from "../components/QuickAccessCards";
import { StatCards } from "../components/StatCards";
import { StorageCard } from "../components/StorageCard";

/**
 * The dashboard: storage, four figures, quick access, then the newest files
 * and shares. The two lists come from their own features through the app.
 */
export function OverviewPage({
  isAdmin = false,
  recentFiles = null,
  recentShares = null,
}: {
  isAdmin?: boolean;
  recentFiles?: ReactNode;
  recentShares?: ReactNode;
}) {
  const { t } = useTranslation("overview");
  const { token } = theme.useToken();
  return (
    <section data-testid="overview-page">
      <Flex vertical gap={token.marginLG}>
        <Typography.Title
          level={1}
          style={{
            margin: 0,
            fontSize: token.fontSizeHeading3,
            fontWeight: 700,
            display: "flex",
            alignItems: "center",
            gap: token.marginXS,
          }}
        >
          <IconLayoutDashboardFilled
            aria-hidden="true"
            focusable="false"
            width="1em"
            height="1em"
          />
          {t("title")}
        </Typography.Title>
        <StorageCard isAdmin={isAdmin} />
        <StatCards />
        <QuickAccessCards />
        {recentFiles}
        {recentShares}
      </Flex>
    </section>
  );
}
