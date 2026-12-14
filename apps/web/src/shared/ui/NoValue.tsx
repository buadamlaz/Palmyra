import { Typography } from "antd";
import { useTranslation } from "react-i18next";
import { visuallyHidden } from "./visuallyHidden";

/**
 * The one mark for an empty value (no description, no size): a quiet "—"
 * that screen readers announce as words, not as a dash.
 */
export function NoValue() {
  const { t } = useTranslation("common");
  return (
    <Typography.Text type="secondary" data-testid="no-value">
      <span aria-hidden="true">—</span>
      <span style={visuallyHidden}>{t("noValue")}</span>
    </Typography.Text>
  );
}
