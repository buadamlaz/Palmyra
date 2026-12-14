import { Typography } from "antd";
import { useTranslation } from "react-i18next";
import { formatDateTime } from "../format/dateTime";

/**
 * A date and time in a table cell: on one line in every language (a long
 * month name must not push the time under it) and marked up as <time>, so
 * browsers and screen readers get the exact moment.
 */
export function DateTimeText({ value, secondary = false }: { value: string; secondary?: boolean }) {
  const { i18n } = useTranslation();
  return (
    <Typography.Text
      {...(secondary ? { type: "secondary" as const } : {})}
      style={{ whiteSpace: "nowrap" }}
    >
      <time dateTime={value}>{formatDateTime(value, i18n.language)}</time>
    </Typography.Text>
  );
}
