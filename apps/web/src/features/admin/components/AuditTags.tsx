import { Tag } from "antd";
import { useTranslation } from "react-i18next";
import type { AuditGroup, AuditResult } from "../types";

const TAG_STYLE = { marginInlineEnd: 0 } as const;

const RESULT_COLORS: Readonly<Record<AuditResult, string>> = {
  success: "success",
  failure: "error",
  denied: "warning",
};

/** The outcome of an event: green when it went through, red when it failed, amber when refused. */
export function ResultTag({ result }: { result: AuditResult }) {
  const { t } = useTranslation("admin");
  return (
    <Tag color={RESULT_COLORS[result]} variant="filled" style={TAG_STYLE} data-testid="result-tag">
      {t(`audit.results.${result}`)}
    </Tag>
  );
}

/** The filter group an event belongs to, as a quiet outlined badge. */
export function GroupTag({ group }: { group: AuditGroup }) {
  const { t } = useTranslation("admin");
  return (
    <Tag variant="outlined" style={TAG_STYLE} data-testid="group-tag">
      {t(`audit.groups.${group}`)}
    </Tag>
  );
}
