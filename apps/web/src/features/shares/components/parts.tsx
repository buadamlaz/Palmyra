import { IconCheck, IconCopy, IconLock, IconWorld } from "@tabler/icons-react";
import { Button, Tag, Tooltip } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { type ShareState, shareUrl } from "../api/api";

const ICON = { "aria-hidden": true, focusable: "false", width: 14, height: 14 } as const;

export function CopyLinkButton({ alias, label }: { alias: string; label?: boolean }) {
  const { t } = useTranslation("shares");
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    const url = shareUrl(alias);
    try {
      await navigator.clipboard.writeText(url);
    } catch {
      // Plain HTTP has no async clipboard; fall back to a hidden field.
      const field = document.createElement("textarea");
      field.value = url;
      field.setAttribute("readonly", "");
      field.style.position = "fixed";
      field.style.opacity = "0";
      document.body.append(field);
      field.select();
      // The only copy path an insecure (plain HTTP) page has.
      // eslint-disable-next-line @typescript-eslint/no-deprecated
      document.execCommand("copy");
      field.remove();
    }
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

/** A readable random password: no look-alike characters. */
export function randomPassword(length = 14): string {
  const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
  // Rejection sampling keeps every character equally likely.
  const limit = 256 - (256 % alphabet.length);
  let out = "";
  while (out.length < length) {
    const bytes = new Uint8Array(length * 2);
    crypto.getRandomValues(bytes);
    for (const byte of bytes) {
      if (byte < limit && out.length < length) {
        out += alphabet[byte % alphabet.length] ?? "";
      }
    }
  }
  return out;
}

/**
 * Saves the QR code drawn inside `box` as a PNG, named after the share.
 * The SVG is rasterised locally; nothing leaves the browser.
 */
export async function downloadQr(box: HTMLElement | null, name: string): Promise<void> {
  const svg = box?.querySelector("svg");
  if (svg === null || svg === undefined) {
    return;
  }
  const size = 720;
  const source = new XMLSerializer().serializeToString(svg);
  const url = URL.createObjectURL(new Blob([source], { type: "image/svg+xml" }));
  try {
    const image = new Image();
    await new Promise<void>((resolve, reject) => {
      image.onload = () => {
        resolve();
      };
      image.onerror = () => {
        reject(new Error("qr image"));
      };
      image.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;
    const context = canvas.getContext("2d");
    if (context === null) {
      return;
    }
    context.fillStyle = "#ffffff";
    context.fillRect(0, 0, size, size);
    const margin = size / 12;
    context.drawImage(image, margin, margin, size - 2 * margin, size - 2 * margin);
    const link = document.createElement("a");
    const slug = name
      .replace(/[^\p{L}\p{N}]+/gu, "-")
      .replace(/^-+|-+$/g, "")
      .toLowerCase();
    link.download = `${slug === "" ? "share" : slug}-qr.png`;
    link.href = canvas.toDataURL("image/png");
    link.click();
  } finally {
    URL.revokeObjectURL(url);
  }
}
