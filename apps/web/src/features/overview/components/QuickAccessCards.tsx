import { Card, Flex, Tag, theme, Typography } from "antd";
import { type Icon, IconDeviceDesktopDown, IconFolders, IconShare2 } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

interface QuickAccessItem {
  key: "files" | "shares" | "receive";
  icon: Icon;
  /** The destination, or `null` while its feature has no page yet. */
  path: string | null;
}

// A card links somewhere only once that page exists; until then it is shown
// as "coming soon" so the dashboard keeps the Palmr v3 shape.
const ITEMS: readonly QuickAccessItem[] = [
  { key: "files", icon: IconFolders, path: "/files" },
  { key: "shares", icon: IconShare2, path: null },
  { key: "receive", icon: IconDeviceDesktopDown, path: null },
];

function QuickAccessCard({ item }: { item: QuickAccessItem }) {
  const { t } = useTranslation("overview");
  const { token } = theme.useToken();
  const Glyph = item.icon;
  const enabled = item.path !== null;
  const body = (
    <Card
      hoverable={enabled}
      data-testid={`quick-access-${item.key}`}
      aria-disabled={enabled ? undefined : true}
      style={{ height: "100%", opacity: enabled ? 1 : 0.75 }}
      styles={{ body: { height: "100%" } }}
    >
      <Flex align="center" gap={token.margin} style={{ height: "100%" }}>
        <span
          aria-hidden="true"
          style={{
            flex: "none",
            width: 48,
            height: 48,
            borderRadius: token.borderRadiusLG,
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            fontSize: 24,
            color: token.colorPrimary,
            background: token.colorFillSecondary,
            border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
          }}
        >
          <Glyph aria-hidden="true" focusable="false" width="1em" height="1em" />
        </span>
        <Flex vertical gap={token.marginXXS} style={{ minWidth: 0, flex: 1 }}>
          <Flex align="center" gap={token.marginXS}>
            <Typography.Text strong ellipsis>
              {t(`quick.${item.key}.title`)}
            </Typography.Text>
            {enabled ? null : (
              <Tag style={{ marginInlineEnd: 0, flex: "none" }}>{t("quick.soon")}</Tag>
            )}
          </Flex>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {t(`quick.${item.key}.description`)}
          </Typography.Text>
        </Flex>
      </Flex>
    </Card>
  );
  return item.path === null ? (
    body
  ) : (
    <Link to={item.path} style={{ display: "block", height: "100%" }}>
      {body}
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
