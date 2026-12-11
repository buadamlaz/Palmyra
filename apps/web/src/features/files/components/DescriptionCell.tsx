import { IconPencil } from "@tabler/icons-react";
import { Button, Flex, Input, theme, Typography } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { useUpdateDescription } from "../api/mutations";
import type { ListItem } from "../types";

export const DESCRIPTION_MAX_LENGTH = 1000;
const ICON = { "aria-hidden": true, focusable: "false", width: 14, height: 14 } as const;

/**
 * A description edited in place, as in Palmr v3: the pencil opens a field,
 * Enter or leaving the field saves, Escape cancels, an empty text clears it.
 */
export function DescriptionCell({ item }: { item: ListItem }) {
  const { t } = useTranslation(["files", "errors"]);
  const { token } = theme.useToken();
  const update = useUpdateDescription();
  const [draft, setDraft] = useState<string | null>(null);
  const current = item.description ?? "";

  const save = () => {
    if (draft === null) {
      return;
    }
    const next = draft.trim();
    setDraft(null);
    if (next === current) {
      return;
    }
    update.mutate({ item, description: next.length === 0 ? null : next });
  };

  if (draft !== null) {
    return (
      <Input
        size="small"
        value={draft}
        maxLength={DESCRIPTION_MAX_LENGTH}
        aria-label={t("files:description.label", { name: item.name })}
        ref={(input) => {
          input?.focus();
        }}
        onClick={(event) => {
          event.stopPropagation();
        }}
        onChange={(event) => {
          setDraft(event.target.value);
        }}
        onPressEnter={save}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.stopPropagation();
            setDraft(null);
          }
        }}
      />
    );
  }

  return (
    <Flex vertical gap={token.marginXXS} style={{ minWidth: 0 }}>
      <Flex
        align="center"
        gap={token.marginXXS}
        className="files-description"
        style={{ minWidth: 0 }}
      >
        <Typography.Text
          type="secondary"
          ellipsis={{ tooltip: current.length > 0 ? current : false }}
          style={{ minWidth: 0, opacity: update.isPending ? 0.5 : 1 }}
        >
          {update.isPending
            ? (update.variables.description ?? "—")
            : current.length > 0
              ? current
              : "—"}
        </Typography.Text>
        <Button
          type="text"
          size="small"
          icon={<IconPencil {...ICON} />}
          aria-label={t("files:description.edit", { name: item.name })}
          title={t("files:description.edit", { name: item.name })}
          style={{ color: token.colorTextTertiary, flex: "none" }}
          onClick={(event) => {
            event.stopPropagation();
            setDraft(current);
          }}
        />
      </Flex>
      {update.isError ? <ErrorAlert error={update.error} /> : null}
    </Flex>
  );
}
