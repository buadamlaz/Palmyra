import { Flex, theme, Typography } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { useUpdateDescription } from "../api/mutations";
import type { ListItem } from "../types";
import { InlineEdit } from "./InlineEdit";
import { UserText } from "../../../shared/ui/UserText";
import { NoValue } from "../../../shared/ui/NoValue";

export const DESCRIPTION_MAX_LENGTH = 1000;

/**
 * A description edited in place, as in Palmr v3: the pencil on hover opens a
 * field, an empty text clears it.
 */
export function DescriptionCell({ item }: { item: ListItem }) {
  const { t } = useTranslation(["files", "errors"]);
  const { token } = theme.useToken();
  const update = useUpdateDescription();
  const [editing, setEditing] = useState(false);
  const current = item.description ?? "";

  const shown = update.isPending ? (update.variables.description ?? "") : current;
  return (
    <Flex vertical gap={token.marginXXS} style={{ minWidth: 0 }}>
      <InlineEdit
        value={current}
        editing={editing}
        onEditingChange={setEditing}
        maxLength={DESCRIPTION_MAX_LENGTH}
        inputLabel={t("files:description.label", { name: item.name })}
        editLabel={t("files:description.edit", { name: item.name })}
        saveLabel={t("files:rename.submit")}
        cancelLabel={t("files:actions.cancel")}
        onSave={(next) => {
          update.mutate({ item, description: next.length === 0 ? null : next });
        }}
        display={
          <Typography.Text
            type="secondary"
            ellipsis={{ tooltip: current.length > 0 ? current : false }}
            style={{ minWidth: 0, opacity: update.isPending ? 0.5 : 1 }}
          >
            {shown.length > 0 ? <UserText>{shown}</UserText> : <NoValue />}
          </Typography.Text>
        }
      />
      {update.isError ? <ErrorAlert error={update.error} /> : null}
    </Flex>
  );
}
