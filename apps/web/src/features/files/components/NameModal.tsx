import { Input, Modal } from "antd";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";

export const NAME_MAX_LENGTH = 255;

interface NameModalProps {
  title: string;
  okText: string;
  initialName: string;
  /** Resolves once saved; a rejection is shown in the dialog. */
  onSubmit: (name: string) => Promise<unknown>;
  onClose: () => void;
}

/** Asks for one name: a new folder, or a new name for a file or folder. Mount it to open it. */
export function NameModal({ title, okText, initialName, onSubmit, onClose }: NameModalProps) {
  const { t } = useTranslation("files");
  const inputId = useId();
  const [name, setName] = useState(initialName);
  const [touched, setTouched] = useState(false);
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<unknown>(null);
  const trimmed = name.trim();
  const invalid = trimmed.length === 0;

  const submit = async () => {
    setTouched(true);
    if (invalid || pending) {
      return;
    }
    setPending(true);
    setFailure(null);
    try {
      await onSubmit(trimmed);
      onClose();
    } catch (error) {
      setFailure(error);
    } finally {
      setPending(false);
    }
  };

  return (
    <Modal
      open
      title={title}
      okText={okText}
      cancelText={t("actions.cancel")}
      confirmLoading={pending}
      onOk={() => {
        void submit();
      }}
      onCancel={onClose}
      destroyOnHidden
    >
      {failure === null ? null : <ErrorAlert error={failure} />}
      <label htmlFor={inputId} style={{ display: "block", marginBlock: 8 }}>
        {t("name.label")}
      </label>
      <Input
        id={inputId}
        value={name}
        maxLength={NAME_MAX_LENGTH}
        status={touched && invalid ? "error" : ""}
        aria-invalid={touched && invalid}
        aria-describedby={touched && invalid ? `${inputId}-error` : undefined}
        onChange={(event) => {
          setName(event.target.value);
        }}
        onPressEnter={() => {
          void submit();
        }}
      />
      {touched && invalid ? (
        <div
          id={`${inputId}-error`}
          role="alert"
          style={{ color: "var(--ant-color-error)", marginTop: 4 }}
        >
          {t("name.required")}
        </div>
      ) : null}
    </Modal>
  );
}
