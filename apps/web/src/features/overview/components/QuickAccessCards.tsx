import { Card, Flex, theme, Typography } from "antd";
import {
  type Icon,
  IconDeviceDesktopDown,
  IconFoldersFilled,
  IconShare2,
} from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { PATHS } from "../../../shared/paths";

interface QuickAccessItem {
  key: "files" | "shares" | "receive";
  icon: Icon;
  path: string;
}

// The same three doors and icons as Palmr v3's dashboard.
const ITEMS: readonly QuickAccessItem[] = [
  { key: "files", icon: IconFoldersFilled, path: PATHS.files },
  { key: "shares", icon: IconShare2, path: PATHS.shares },
  { key: "receive", icon: IconDeviceDesktopDown, path: PATHS.reverseShares },
];

function QuickAccessCard({ item }: { item: QuickAccessItem }) {
  const { t } = useTranslation("overview");
  const { token } = theme.useToken();
  const Glyph = item.icon;
  return (
    <Link to={item.path} style={{ display: "block", height: "100%" }}>
      {/* A plain card as in v3: no hover shadow or outline. */}
      <Card
        data-testid={`quick-access-${item.key}`}
        style={{ height: "100%" }}
        styles={{ body: { height: "100%" } }}
      >
        <Flex align="center" gap={token.margin} style={{ height: "100%" }}>
          <span
            aria-hidden="true"
            style={{
              flexShrink: 0,
              width: 48,
              height: 48,
              borderRadius: token.borderRadiusLG,
              display: "inline-flex",
              alignItems: "center",
              justifyContent: "center",
              fontSize: 24,
              color: token.colorPrimary,
              background: token.colorFillQuaternary,
              border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
            }}
          >
            <Glyph aria-hidden="true" focusable="false" width="1em" height="1em" />
          </span>
          <Flex vertical gap={token.marginXXS} style={{ minWidth: 0 }}>
            <Typography.Text strong style={{ fontSize: token.fontSizeLG }}>
              {t(`quick.${item.key}.title`)}
            </Typography.Text>
            <Typography.Text type="secondary">{t(`quick.${item.key}.description`)}</Typography.Text>
          </Flex>
        </Flex>
      </Card>
    </Link>
  );
}

/** Palmr v3's quick-access row: My Files, My Shares and receive links. */
export function QuickAccessCards() {
  const { token } = theme.useToken();
  return (
    <div
      data-testid="quick-access"
      style={{
        display: "grid",
        gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))",
        gap: token.margin,
      }}
    >
      {ITEMS.map((item) => (
        <QuickAccessCard key={item.key} item={item} />
      ))}
    </div>
  );
}
