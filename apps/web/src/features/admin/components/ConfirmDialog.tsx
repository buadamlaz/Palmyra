import { Modal } from "antd";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { type DialogIcon, DialogTitle } from "../../../shared/ui/DialogTitle";

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  /** The action's icon, shown before the title. */
  icon: DialogIcon;
  description: ReactNode;
  confirmLabel: string;
  danger?: boolean;
  loading?: boolean;
  /** The action waits, for example for figures still loading. */
  disabled?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  icon,
  description,
  confirmLabel,
  danger = false,
  loading = false,
  disabled = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const { t } = useTranslation("admin");
  return (
    <Modal
      open={open}
      title={<DialogTitle icon={icon}>{title}</DialogTitle>}
      okText={confirmLabel}
      cancelText={t("common.cancel")}
      okButtonProps={{ danger, loading, disabled }}
      cancelButtonProps={{ disabled: loading }}
      onOk={onConfirm}
      onCancel={onCancel}
      centered
      destroyOnHidden
      width={440}
      mask={{ closable: !loading }}
      keyboard={!loading}
    >
      {description}
    </Modal>
  );
}
