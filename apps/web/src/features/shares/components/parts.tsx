import { IconCheck, IconCopy, IconLock, IconMail, IconTrash, IconWorld } from "@tabler/icons-react";
import { Button, Flex, Tag, theme, Tooltip, Typography } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { formatDateTime } from "../../../shared/format/dateTime";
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

/** `stacked` in table cells, `inline` next to other tags. */
export type StateTagLayout = "stacked" | "inline";

export function StateTag({
  state,
  expiresAt,
  layout = "stacked",
}: {
  state: ShareState;
  expiresAt: string | null;
  layout?: StateTagLayout;
}) {
  const { t, i18n } = useTranslation("shares");
  const { token } = theme.useToken();
  if (state !== "active") {
    const color = state === "expired" || state === "exhausted" ? "error" : "default";
    return <Tag color={color}>{t(`state.${state}`)}</Tag>;
  }
  // The badge always names the state; how long an active link still works is
  // a separate, quieter line, so the Status column never mixes the two.
  const expiry =
    expiresAt === null
      ? t("expiry.never")
      : t("expiry.left", { time: leftOf(expiresAt, i18n.language) });
  return (
    <Flex
      vertical={layout === "stacked"}
      align={layout === "stacked" ? "flex-start" : "center"}
      gap={layout === "stacked" ? token.marginXXS : token.marginXS}
    >
      <Tag color="success" style={{ marginInlineEnd: 0 }}>
        {t("state.active")}
      </Tag>
      <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
        {expiry}
      </Typography.Text>
    </Flex>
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

/** The share deletes its files when it expires. */
export function ExpiryDeleteTag({ expiresAt }: { expiresAt: string }) {
  const { t, i18n } = useTranslation("shares");
  return (
    <Tag color="warning" icon={<IconTrash {...ICON} style={{ marginInlineEnd: 4 }} />}>
      {t("detail.deletesFiles", { date: formatDateTime(expiresAt, i18n.language) })}
    </Tag>
  );
}

/** The owner is mailed when files are downloaded. */
export function NotifyTag() {
  const { t } = useTranslation("shares");
  return (
    <Tag color="success" icon={<IconMail {...ICON} style={{ marginInlineEnd: 4 }} />}>
      {t("detail.notifyOn")}
    </Tag>
  );
}
