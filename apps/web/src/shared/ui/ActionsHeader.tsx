import { visuallyHidden } from "./visuallyHidden";

/**
 * The header of a table's row-actions column: never drawn (the column is
 * only as wide as its buttons, so a word there would be clipped), always read
 * by screen readers, the same in every table.
 */
export function ActionsHeader({ label }: { label: string }) {
  return <span style={visuallyHidden}>{label}</span>;
}
