import { IconChevronRight } from "@tabler/icons-react";
import { Breadcrumb, Flex, theme, Typography } from "antd";
import type { ReactNode } from "react";
import { Link } from "react-router";
import { UserText } from "./UserText";

const ICON_SLOT = { display: "inline-flex", flex: "none" } as const;

/** One breadcrumb step after the dashboard; a step with `onOpen` or `to` is a link. */
export interface PageCrumb {
  key: string;
  label: ReactNode;
  icon?: ReactNode;
  to?: string;
  onOpen?: () => void;
}

interface PageHeaderProps {
  icon: ReactNode;
  title: string;
  /** Where the breadcrumb starts: the dashboard. */
  home: { label: string; icon: ReactNode; to: string };
  /** The steps after the dashboard; the last one is the current page. Defaults to the title. */
  crumbs?: readonly PageCrumb[];
  actions?: ReactNode;
}

function crumbFace(icon: ReactNode, label: ReactNode, gap: number) {
  return (
    <span style={{ display: "inline-flex", alignItems: "center", gap }}>
      {icon === undefined || icon === null ? null : (
        <span aria-hidden="true" style={ICON_SLOT}>
          {icon}
        </span>
      )}
      <UserText>{label}</UserText>
    </span>
  );
}

/**
 * The page header of the design package: the breadcrumb from the dashboard,
 * then the icon and title with the page actions on the far side.
 */
export function PageHeader({ icon, title, home, crumbs, actions }: PageHeaderProps) {
  const { token } = theme.useToken();
  const gap = token.marginXXS + 2;
  const steps: readonly PageCrumb[] = crumbs ?? [{ key: "current", label: title }];
  const linkStyle = { color: token.colorTextTertiary } as const;
  return (
    <header data-testid="page-header" style={{ marginBottom: token.marginLG }}>
      <Breadcrumb
        separator={
          <span aria-hidden="true" style={{ ...ICON_SLOT, height: "100%", alignItems: "center" }}>
            <IconChevronRight width={14} height={14} focusable="false" />
          </span>
        }
        style={{ marginBottom: token.marginSM }}
        items={[
          {
            title: (
              <Link to={home.to} style={linkStyle}>
                {crumbFace(home.icon, home.label, gap)}
              </Link>
            ),
          },
          ...steps.map((step, index) => {
            const last = index === steps.length - 1;
            if (last) {
              return {
                key: step.key,
                title: (
                  <span aria-current="page" style={{ color: token.colorText, fontWeight: 500 }}>
                    {crumbFace(step.icon, step.label, gap)}
                  </span>
                ),
              };
            }
            const face = crumbFace(step.icon, step.label, gap);
            return {
              key: step.key,
              title:
                step.to !== undefined ? (
                  <Link
                    to={step.to}
                    style={linkStyle}
                    onClick={(event) => {
                      if (step.onOpen !== undefined) {
                        event.preventDefault();
                        step.onOpen();
                      }
                    }}
                  >
                    {face}
                  </Link>
                ) : (
                  face
                ),
            };
          }),
        ]}
      />
      <Flex align="center" justify="space-between" gap={token.marginSM} wrap>
        <Typography.Title
          level={1}
          style={{
            margin: 0,
            fontSize: token.fontSizeHeading2,
            lineHeight: 1.2,
            fontWeight: 700,
            letterSpacing: "-0.01em",
            display: "flex",
            alignItems: "center",
            gap: token.marginXS + 2,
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
    </header>
  );
}
