import { Flex, theme, Typography } from "antd";
import { IconLayoutDashboardFilled } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { QuickAccessCards } from "../components/QuickAccessCards";
import { StorageCard } from "../components/StorageCard";

/** The dashboard, laid out like Palmr v3: title, storage usage, quick access. */
export function OverviewPage({ isAdmin = false }: { isAdmin?: boolean }) {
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
        <QuickAccessCards />
      </Flex>
    </section>
  );
}
