import { Card, Flex, theme, Typography } from "antd";
import { type Icon, IconFolders, IconInbox, IconShare2 } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { PATHS } from "../../../shared/paths";

type Tone = "primary" | "orange" | "blue";

interface QuickAccessItem {
  key: "files" | "shares" | "receive";
  icon: Icon;
  path: string;
  tone: Tone;
}

// The same three doors as Palmr v3's dashboard, each with its own colour.
const ITEMS: readonly QuickAccessItem[] = [
  { key: "files", icon: IconFolders, path: PATHS.files, tone: "primary" },
  { key: "shares", icon: IconShare2, path: PATHS.shares, tone: "orange" },
  { key: "receive", icon: IconInbox, path: PATHS.reverseShares, tone: "blue" },
];

function QuickAccessCard({ item }: { item: QuickAccessItem }) {
  const { t } = useTranslation("overview");
  const { token } = theme.useToken();
  const Glyph = item.icon;
  const tones: Record<Tone, string> = {
    primary: token.colorPrimary,
    orange: token.orange7,
    blue: token.blue6,
  };
  return (
    <Link to={item.path} style={{ display: "block", height: "100%" }}>
      <Card
        hoverable
        data-testid={`quick-access-${item.key}`}
        style={{ height: "100%" }}
        styles={{ body: { height: "100%" } }}
      >
        <Flex vertical gap={token.marginSM}>
          <span
            aria-hidden="true"
            style={{
              width: 44,
              height: 44,
              borderRadius: token.borderRadiusLG,
              display: "inline-flex",
              alignItems: "center",
              justifyContent: "center",
              fontSize: 22,
              color: token.colorBgContainer,
              background: tones[item.tone],
            }}
          >
            <Glyph aria-hidden="true" focusable="false" width="1em" height="1em" />
          </span>
          <Typography.Text strong style={{ fontSize: token.fontSizeLG }}>
            {t(`quick.${item.key}.title`)}
          </Typography.Text>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {t(`quick.${item.key}.description`)}
          </Typography.Text>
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
