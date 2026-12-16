import { DatePicker, Flex, Select, theme } from "antd";
import dayjs from "dayjs";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { SearchInput } from "../../../shared/ui/SearchInput";
import type { AuditListParams } from "../api/params";
import { AUDIT_GROUPS, AUDIT_RESULTS, type AuditGroup, type AuditResult } from "../types";

const SEARCH_DEBOUNCE_MS = 300;
const DAY_FORMAT = "YYYY-MM-DD";

type AuditFilterChange = Partial<Pick<AuditListParams, "group" | "result" | "from" | "to">>;

interface AuditToolbarProps {
  params: AuditListParams;
  onSearch: (q: string) => void;
  onChange: (change: AuditFilterChange) => void;
}

/** The audit log's filters: a search, the event type, the result and a date range. */
export function AuditToolbar({ params, onSearch, onChange }: AuditToolbarProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const [draft, setDraft] = useState(params.q);
  const [seenQuery, setSeenQuery] = useState(params.q);
  if (params.q !== seenQuery) {
    setSeenQuery(params.q);
    if (draft.trim() !== params.q) {
      setDraft(params.q);
    }
  }

  useEffect(() => {
    const next = draft.trim();
    if (next === params.q) {
      return;
    }
    const timer = window.setTimeout(() => {
      onSearch(next);
    }, SEARCH_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [draft, params.q, onSearch]);

  return (
    <Flex
      gap={token.marginXS}
      wrap
      align="center"
      role="search"
      aria-label={t("audit.filters.label")}
    >
      <SearchInput
        allowClear
        value={draft}
        placeholder={t("audit.filters.searchPlaceholder")}
        aria-label={t("audit.filters.search")}
        style={{ flex: "1 1 220px", maxWidth: 320 }}
        onChange={(event) => {
          setDraft(event.target.value);
        }}
        onSearch={(value) => {
          setDraft(value);
          onSearch(value.trim());
        }}
      />
      <Select<AuditGroup | "all">
        aria-label={t("audit.filters.group")}
        value={params.group ?? "all"}
        style={{ width: 170 }}
        options={[
          { value: "all", label: t("audit.filters.allGroups") },
          ...AUDIT_GROUPS.map((group) => ({ value: group, label: t(`audit.groups.${group}`) })),
        ]}
        onChange={(group) => {
          onChange({ group: group === "all" ? null : group });
        }}
      />
      <Select<AuditResult | "all">
        aria-label={t("audit.filters.result")}
        value={params.result ?? "all"}
        style={{ width: 150 }}
        options={[
          { value: "all", label: t("audit.filters.allResults") },
          ...AUDIT_RESULTS.map((result) => ({
            value: result,
            label: t(`audit.results.${result}`),
          })),
        ]}
        onChange={(result) => {
          onChange({ result: result === "all" ? null : result });
        }}
      />
      <DatePicker.RangePicker
        value={[
          params.from === null ? null : dayjs(params.from),
          params.to === null ? null : dayjs(params.to),
        ]}
        placeholder={[t("audit.filters.from"), t("audit.filters.to")]}
        disabledDate={(day) => day.isAfter(dayjs(), "day")}
        onChange={(days) => {
          onChange({
            from: days?.[0]?.format(DAY_FORMAT) ?? null,
            to: days?.[1]?.format(DAY_FORMAT) ?? null,
          });
        }}
      />
    </Flex>
  );
}
