import { theme, Typography } from "antd";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Provider, ProviderPreset } from "../types";
import { ProviderForm } from "./ProviderForm";

export type ProviderEditorTarget =
  | { mode: "create"; preset?: ProviderPreset; enable?: boolean }
  | { mode: "edit"; provider: Provider };

interface ProviderEditorProps {
  target: ProviderEditorTarget;
  onClose: () => void;
  onCreated?: (id: string, name: string) => void;
}

/**
 * The provider form as in Palmr v3: it takes the list's place inside the
 * providers card, and Cancel or a save brings the list back.
 */
export function ProviderEditor({ target, onClose, onCreated }: ProviderEditorProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const top = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const element = top.current;
    if (element !== null && "scrollIntoView" in element) {
      element.scrollIntoView({ block: "nearest" });
    }
  }, []);

  let title: string;
  if (target.mode === "edit") {
    title = target.provider.displayName;
  } else if (target.preset !== undefined) {
    title = target.preset.displayName;
  } else {
    title = t("providers.editor.createTitle");
  }

  return (
    <div ref={top} data-testid="provider-editor">
      <Typography.Title level={4} style={{ marginTop: 0, fontSize: token.fontSizeLG }}>
        {title}
      </Typography.Title>
      <ProviderForm
        mode={target.mode}
        provider={target.mode === "edit" ? target.provider : null}
        preset={target.mode === "create" ? target.preset : undefined}
        enable={target.mode === "create" && target.enable === true}
        onClose={onClose}
        {...(onCreated === undefined ? {} : { onCreated })}
      />
    </div>
  );
}
