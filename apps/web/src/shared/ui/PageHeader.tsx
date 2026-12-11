import { Breadcrumb, Divider, Flex, theme, Typography } from "antd";
import type { ReactNode } from "react";
import { Link } from "react-router";

const ICON_SLOT = { display: "inline-flex", flex: "none" } as const;

interface PageHeaderProps {
  icon: ReactNode;
  title: string;
  /** Where the breadcrumb starts: the dashboard. */
  home: { label: string; icon: ReactNode; to: string };
  actions?: ReactNode;
}

/** The Palmr v3 page header: icon and title, page actions, a rule and a breadcrumb. */
export function PageHeader({ icon, title, home, actions }: PageHeaderProps) {
  const { token } = theme.useToken();
  return (
    <header data-testid="page-header">
      <Flex align="center" justify="space-between" gap={token.marginSM} wrap>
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
          <span aria-hidden="true" style={ICON_SLOT}>
            {icon}
          </span>
          {title}
        </Typography.Title>
        {actions === undefined ? null : (
          <Flex gap={token.marginXS} wrap>
            {actions}
          </Flex>
        )}
      </Flex>
      <Divider style={{ marginBlock: token.margin }} />
      <Breadcrumb
        items={[
          {
            title: (
              <Link
                to={home.to}
                style={{ display: "inline-flex", alignItems: "center", gap: token.marginXXS }}
              >
                <span aria-hidden="true" style={ICON_SLOT}>
                  {home.icon}
                </span>
                {home.label}
              </Link>
            ),
          },
          {
            title: (
              <span
                aria-current="page"
                style={{ display: "inline-flex", alignItems: "center", gap: token.marginXXS }}
              >
                <span aria-hidden="true" style={ICON_SLOT}>
                  {icon}
                </span>
                {title}
              </span>
            ),
          },
        ]}
      />
    </header>
  );
}
