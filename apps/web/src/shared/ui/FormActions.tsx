import { Flex, theme } from "antd";
import type { ReactNode } from "react";

interface FormActionsProps {
  /** The buttons, in reading order; they sit on the right as in Palmr v3. */
  children: ReactNode;
  /** Optional content on the left of the row, such as a note or a picker. */
  start?: ReactNode;
}

/**
 * The action row of a card or form: every action button of the app sits at the
 * right end of its card, the same way Palmr v3 lays them out.
 */
export function FormActions({ children, start }: FormActionsProps) {
  const { token } = theme.useToken();
  return (
    <Flex justify="flex-end" align="center" gap={token.marginSM} wrap>
      {start === undefined ? null : (
        <div style={{ flex: "1 1 240px", minWidth: 0, marginRight: "auto" }}>{start}</div>
      )}
      <Flex justify="flex-end" align="center" gap={token.marginXS} wrap>
        {children}
      </Flex>
    </Flex>
  );
}
