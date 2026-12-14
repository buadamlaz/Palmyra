import { Flex, theme, Typography } from "antd";
import type { ComponentType, ReactNode } from "react";

/** A Tabler icon component, drawn at the dialog title size. */
export type DialogIcon = ComponentType<{
  width: number;
  height: number;
  "aria-hidden": true;
  focusable: "false";
}>;

/**
 * Every dialog's title, as in Palmr v3: the action's icon, the title and an
 * optional quieter second line (what the dialog acts on).
 */
export function DialogTitle({
  icon: Icon,
  children,
  subtitle,
}: {
  icon: DialogIcon;
  children: ReactNode;
  subtitle?: ReactNode;
}) {
  const { token } = theme.useToken();
  return (
    <Flex align="center" gap={token.marginXS}>
      <span style={{ display: "inline-flex", flex: "none" }}>
        <Icon width={20} height={20} aria-hidden={true} focusable="false" />
      </span>
      {subtitle === undefined ? (
        <span>{children}</span>
      ) : (
        <Flex vertical gap={2} style={{ minWidth: 0 }}>
          <span>{children}</span>
          <Typography.Text type="secondary" style={{ fontWeight: 400, fontSize: token.fontSize }}>
            {subtitle}
          </Typography.Text>
        </Flex>
      )}
    </Flex>
  );
}
