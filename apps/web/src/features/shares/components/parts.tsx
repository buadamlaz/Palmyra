import { IconCheck, IconCopy, IconLock, IconWorld } from "@tabler/icons-react";
import { Button, Tag, Tooltip } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { copyText } from "../../../shared/ui/links";
import { type ShareState, shareUrl } from "../api/api";

export { downloadQr, hasLetterAndDigit, randomPassword } from "../../../shared/ui/links";

const ICON = { "aria-hidden": true, focusable: "false", width: 14, height: 14 } as const;

export function CopyLinkButton({ alias, label }: { alias: string; label?: boolean }) {
  const { t } = useTranslation("shares");
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await copyText(shareUrl(alias));
    setCopied(true);
    window.setTimeout(() => {
      setCopied(false);
    }, 1600);
  };
  const text = copied ? t("actions.copied") : t("actions.copy");
  const icon = copied ? <IconCheck {...ICON} /> : <IconCopy {...ICON} />;
  return label === true ? (
    <Button icon={icon} onClick={() => void copy()}>
      {text}
    </Button>
  ) : (
    <Tooltip title={text}>
      <Button type="text" size="small" icon={icon} aria-label={text} onClick={() => void copy()} />
    </Tooltip>
  );
}

function leftOf(expiresAt: string, language: string): string {
  const ms = new Date(expiresAt).getTime() - Date.now();
  const hours = ms / 3_600_000;
  const [value, unit] =
    hours < 1
      ? [Math.max(1, Math.ceil(ms / 60_000)), "minute"]
      : hours < 48
        ? [Math.ceil(hours), "hour"]
        : [Math.ceil(hours / 24), "day"];
  return new Intl.NumberFormat(language, { style: "unit", unit, unitDisplay: "long" }).format(
    value,
  );
}

export function StateTag({ state, expiresAt }: { state: ShareState; expiresAt: string | null }) {
  const { t, i18n } = useTranslation("shares");
  if (state !== "active") {
    const color = state === "expired" || state === "exhausted" ? "error" : "default";
    return <Tag color={color}>{t(`state.${state}`)}</Tag>;
  }
  return (
    <Tag color={expiresAt === null ? "default" : "processing"}>
      {expiresAt === null
        ? t("expiry.never")
        : t("expiry.left", { time: leftOf(expiresAt, i18n.language) })}
    </Tag>
  );
}

export function SecurityTag({ password }: { password: boolean }) {
  const { t } = useTranslation("shares");
  return password ? (
    <Tag color="success" icon={<IconLock {...ICON} style={{ marginInlineEnd: 4 }} />}>
      {t("security.password")}
    </Tag>
  ) : (
    <Tag icon={<IconWorld {...ICON} style={{ marginInlineEnd: 4 }} />}>{t("security.open")}</Tag>
  );
}
