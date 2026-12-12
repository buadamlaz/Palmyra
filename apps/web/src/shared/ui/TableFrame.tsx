import { ConfigProvider, theme } from "antd";
import type { ReactNode, ThHTMLAttributes } from "react";

/**
 * The frame every list table uses: a soft border, a light header row and no
 * column separators. Wrap an antd Table and pass `headerCell` to its
 * `components.header.cell` so the header text matches the other pages.
 */
export function TableFrame({ children }: { children: ReactNode }) {
  const { token } = theme.useToken();
  return (
    <div
      style={{
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG,
        overflow: "hidden",
      }}
    >
      <ConfigProvider
        theme={{
          components: {
            Table: {
              headerBg: token.colorFillQuaternary,
              headerSplitColor: "transparent",
              borderColor: "transparent",
              rowHoverBg: token.colorFillTertiary,
              headerBorderRadius: 0,
            },
          },
        }}
      >
        {children}
      </ConfigProvider>
    </div>
  );
}

/** The header cell of a framed table. */
export function TableHeaderCell(props: ThHTMLAttributes<HTMLTableCellElement>) {
  const { token } = theme.useToken();
  return (
    <th
      {...props}
      style={{
        ...props.style,
        fontSize: token.fontSizeSM,
        fontWeight: 600,
        color: token.colorTextSecondary,
        borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
      }}
    />
  );
}
