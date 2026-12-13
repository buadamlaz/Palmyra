import { theme } from "antd";
import { useState, type ReactNode } from "react";

interface GridTileProps {
  onOpen: () => void;
  children: ReactNode;
}

/**
 * One tile of a file grid. Hover tints the background exactly like a table
 * row (TableFrame's rowHoverBg), with no lift or shadow, so the grid and list
 * views of the same items feel the same.
 */
export function GridTile({ onOpen, children }: GridTileProps) {
  const { token } = theme.useToken();
  const [hovered, setHovered] = useState(false);
  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onOpen}
      onKeyDown={(event) => {
        // Only the tile itself: Enter on its menu button must not open it.
        if (event.target === event.currentTarget && (event.key === "Enter" || event.key === " ")) {
          event.preventDefault();
          onOpen();
        }
      }}
      onMouseEnter={() => {
        setHovered(true);
      }}
      onMouseLeave={() => {
        setHovered(false);
      }}
      style={{
        cursor: "pointer",
        padding: token.paddingSM,
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG,
        background: hovered ? token.colorFillTertiary : token.colorBgContainer,
        transition: `background ${token.motionDurationMid}`,
      }}
    >
      {children}
    </div>
  );
}
