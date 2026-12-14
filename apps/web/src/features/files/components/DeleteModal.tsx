import { Alert, Flex, Modal, Skeleton, Typography } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { useDeleteItems } from "../api/mutations";
import { useDeletionImpact } from "../api/queries";
import type { Selection } from "../types";
import { IconTrash } from "@tabler/icons-react";
import { DialogTitle } from "../../../shared/ui/DialogTitle";

interface DeleteModalProps {
  selection: Selection;
  onClose: () => void;
  onDeleted: () => void;
}

/**
 * Shows what a deletion removes before it happens, including the shares
 * that would lose items, then deletes. Mount it to open it.
 */
export function DeleteModal({ selection, onClose, onDeleted }: DeleteModalProps) {
  const { t, i18n } = useTranslation("files");
  const remove = useDeleteItems();
  const impact = useDeletionImpact(selection, !remove.isIdle);
  const [partial, setPartial] = useState(false);

  return (
    <Modal
      open
      title={<DialogTitle icon={IconTrash}>{t("delete.title")}</DialogTitle>}
      okText={t("delete.submit")}
      cancelText={t("actions.cancel")}
      okButtonProps={{ danger: true, disabled: impact.data === undefined }}
      confirmLoading={remove.isPending}
      onOk={() => {
        remove.mutate(selection, {
          onSuccess: (result) => {
            onDeleted();
            if (result.failed.length > 0) {
              setPartial(true);
            } else {
              onClose();
            }
          },
        });
      }}
      onCancel={onClose}
      destroyOnHidden
    >
      <Flex vertical gap={12} data-testid="delete-impact">
        {remove.isError ? <ErrorAlert error={remove.error} /> : null}
        {partial ? <Alert type="warning" showIcon title={t("delete.partial")} /> : null}
        {impact.isError ? <ErrorAlert error={impact.error} /> : null}
        {impact.data === undefined ? (
          impact.isError ? null : (
            <Skeleton active title={false} paragraph={{ rows: 2 }} />
          )
        ) : (
          <>
            <Typography.Text>
              {t("delete.summary", {
                files: t("delete.files", { count: impact.data.files }),
                folders: t("delete.folders", { count: impact.data.folders }),
                size: formatBytes(impact.data.totalBytes, i18n.language),
              })}
            </Typography.Text>
            <Typography.Text type="secondary">{t("delete.permanent")}</Typography.Text>
            {impact.data.affectedShareCount > 0 ? (
              <Alert
                type="warning"
                showIcon
                title={t("delete.sharesWarning")}
                description={
                  <ul style={{ margin: 0, paddingInlineStart: 18 }}>
                    {impact.data.affectedShares.map((share) => (
                      <li key={share.id}>{share.name ?? share.alias}</li>
                    ))}
                  </ul>
                }
              />
            ) : null}
          </>
        )}
      </Flex>
    </Modal>
  );
}
