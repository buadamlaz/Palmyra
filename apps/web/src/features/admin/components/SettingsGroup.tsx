import { Divider, Flex, theme, Typography } from "antd";
import { IconChevronDown, IconChevronUp } from "@tabler/icons-react";
import { createContext, type ReactNode, useId } from "react";

/**
 * The title of the group a section sits in, or `null` outside a group. A
 * section inside a group drops its card, and its heading when it would
 * only repeat the group's.
 */
export const SettingsGroupTitle = createContext<string | null>(null);

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

interface SettingsGroupProps {
  id: string;
  icon: ReactNode;
  title: string;
  description: string;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}

/** A Palmr v3 settings group: a card whose header opens and closes it. */
export function SettingsGroup({
  id,
  icon,
  title,
  description,
  open,
  onToggle,
  children,
}: SettingsGroupProps) {
  const { token } = theme.useToken();
  const bodyId = useId();
  const titleId = useId();
  return (
    <section
      id={id}
      aria-labelledby={titleId}
      data-testid={`settings-group-${id}`}
      style={{
        background: token.colorBgContainer,
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG,
        padding: token.paddingLG,
        minWidth: 0,
        scrollMarginTop: 80,
      }}
    >
      <button
        type="button"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={onToggle}
        style={{
          all: "unset",
          boxSizing: "border-box",
          width: "100%",
          cursor: "pointer",
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: token.margin,
          borderRadius: token.borderRadius,
        }}
      >
        <Flex align="center" gap={token.marginLG} style={{ minWidth: 0 }}>
          <span
            aria-hidden="true"
            style={{ display: "inline-flex", fontSize: 22, color: token.colorTextSecondary }}
          >
            {icon}
          </span>
          <Flex vertical gap={token.marginXXS} style={{ minWidth: 0 }}>
            <Typography.Title
              level={2}
              id={titleId}
              style={{ margin: 0, fontSize: token.fontSizeHeading4, fontWeight: 600 }}
            >
              {title}
            </Typography.Title>
            <Typography.Text type="secondary">{description}</Typography.Text>
          </Flex>
        </Flex>
        <span style={{ display: "inline-flex", color: token.colorTextSecondary, fontSize: 20 }}>
          {open ? <IconChevronUp {...ICON} /> : <IconChevronDown {...ICON} />}
        </span>
      </button>
      {open ? (
        <div id={bodyId}>
          <Divider style={{ marginBlock: token.marginLG }} />
          <SettingsGroupTitle.Provider value={title}>
            <Flex vertical gap={token.marginXL}>
              {children}
            </Flex>
          </SettingsGroupTitle.Provider>
        </div>
      ) : null}
    </section>
  );
}
