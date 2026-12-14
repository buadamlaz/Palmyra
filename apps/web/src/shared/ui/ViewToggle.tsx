import { IconLayoutGrid, IconTable } from "@tabler/icons-react";
import { Segmented } from "antd";
import { visuallyHidden } from "./visuallyHidden";

export type ViewMode = "table" | "grid";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/**
 * The table / grid switch of the file lists. Each option is an icon with a
 * tooltip and a hidden name, so a screen reader announces "Table" and "Grid"
 * instead of two unnamed radio buttons.
 */
export function ViewToggle({
  value,
  onChange,
  labels,
}: {
  value: ViewMode;
  onChange: (next: ViewMode) => void;
  labels: { group: string; table: string; grid: string };
}) {
  const option = (mode: ViewMode, icon: React.ReactNode, name: string) => ({
    value: mode,
    icon,
    title: name,
    label: <span style={visuallyHidden}>{name}</span>,
  });
  return (
    <Segmented<ViewMode>
      aria-label={labels.group}
      value={value}
      onChange={onChange}
      options={[
        option("table", <IconTable {...ICON} />, labels.table),
        option("grid", <IconLayoutGrid {...ICON} />, labels.grid),
      ]}
    />
  );
}
