import { Typography } from "antd";
import type { ComponentProps, KeyboardEvent, MouseEvent } from "react";

type LinkProps = ComponentProps<typeof Typography.Link>;

/**
 * Link-styled text that runs an action instead of navigating (open a
 * folder, open a details dialog). An anchor without `href` is skipped by
 * Tab, so this one is a focusable button for keyboards and screen readers:
 * Enter and Space run it like a click.
 */
export function ActionLink({
  onClick,
  ...props
}: Omit<LinkProps, "onClick" | "href"> & {
  onClick: (event: MouseEvent<HTMLElement> | KeyboardEvent<HTMLElement>) => void;
}) {
  return (
    <Typography.Link
      {...props}
      role="button"
      tabIndex={0}
      onClick={onClick}
      onKeyDown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          onClick(event);
        }
      }}
    />
  );
}
