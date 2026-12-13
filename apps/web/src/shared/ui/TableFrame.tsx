import { ConfigProvider, theme } from "antd";
import type { ReactNode, ThHTMLAttributes } from "react";

/**
 * The frame every list table uses: a flat, bordered frame (no shadow, so it
 * sits cleanly inside the surrounding card), a light header row and no column
 * separators. Wrap an antd Table and pass
 * `TableHeaderCell` to its `components.header.cell` so the header text
 * matches the other pages. Both are module-level components, so the header
 * cells are not remounted on every render.
 */
export function TableFrame({ children, testId }: { children: ReactNode; testId?: string }) {
  const { token } = theme.useToken();
  return (
    <div
      {...(testId === undefined ? {} : { "data-testid": testId })}
      style={{
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG,
        overflowX: "auto",
        overflowY: "hidden",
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
