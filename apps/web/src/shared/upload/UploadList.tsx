import {
  IconCircleCheckFilled,
  IconPlayerPause,
  IconPlayerPlay,
  IconRefresh,
  IconX,
} from "@tabler/icons-react";
import { Button, Flex, theme, Typography } from "antd";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useErrorMessage } from "../errors";
import { formatBytes } from "../format/bytes";
import { FileTypeIcon } from "../ui/FileTypeIcon";
import { UserText } from "../ui/UserText";
import type { UploadEntry } from "./engine";
import { formatDuration, totalsOf } from "./totals";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** What a row can do; a missing handler hides its button. */
export interface UploadListActions {
  /** Pause and resume. The public receive page leaves it out. */
  onPause?: (key: string) => void;
  onResume?: (key: string) => void;
  onRetry: (key: string) => void;
  onCancel: (key: string) => void;
}

function Bar({ percent, color }: { percent: number; color: string }) {
  const { token } = theme.useToken();
  return (
    <div
      style={{
        height: 6,
        borderRadius: 4,
        overflow: "hidden",
        background: token.colorFillSecondary,
      }}
    >
      <i
        style={{
          display: "block",
          height: "100%",
          width: `${String(percent)}%`,
          borderRadius: 4,
          background: color,
          transition: "width .3s",
        }}
      />
    </div>
  );
}

function ErrorText({ error }: { error: unknown }) {
  const { t } = useTranslation("common");
  const message = useErrorMessage(error);
  return <>{error === "unsupported" ? t("upload.unsupported") : message}</>;
}

function Row({ entry, actions }: { entry: UploadEntry; actions: UploadListActions }) {
  const { t, i18n } = useTranslation("common");
  const { token } = theme.useToken();
  const percent =
    entry.size === 0 ? (entry.state === "done" ? 100 : 0) : (entry.sent / entry.size) * 100;

  const status = (() => {
    switch (entry.state) {
      case "preparing":
        return t("upload.state.preparing");
      case "queued":
        return t("upload.state.queued");
      case "uploading":
        return t("upload.uploading");
      case "retrying":
        return t("upload.state.retrying");
      case "paused":
        return t("upload.state.paused");
      case "done":
        return t("upload.state.done");
      case "canceled":
        return t("upload.state.canceled");
      case "error":
        return <ErrorText error={entry.error} />;
    }
  })();
  const tone =
    entry.state === "error"
      ? token.colorError
      : entry.state === "retrying" || entry.state === "paused"
        ? token.colorWarning
        : entry.state === "done"
          ? token.colorSuccess
          : token.colorPrimary;
  const settled = entry.state === "done" || entry.state === "canceled";

  const button = (label: string, icon: ReactNode, onClick: () => void) => (
    <Button
      type="text"
      size="small"
      icon={icon}
      aria-label={label}
      title={label}
      onClick={onClick}
    />
  );
  const action = (() => {
    const name = entry.name;
    if (
      actions.onPause !== undefined &&
      (entry.state === "uploading" || entry.state === "queued" || entry.state === "retrying")
    ) {
      const pause = actions.onPause;
      return button(t("upload.pause", { name }), <IconPlayerPause {...ICON} />, () => {
        pause(entry.key);
      });
    }
    if (actions.onResume !== undefined && entry.state === "paused") {
      const resume = actions.onResume;
      return button(t("upload.resume", { name }), <IconPlayerPlay {...ICON} />, () => {
        resume(entry.key);
      });
    }
    if (entry.state === "error" && entry.error !== "unsupported") {
      return button(t("upload.retry", { name }), <IconRefresh {...ICON} />, () => {
        actions.onRetry(entry.key);
      });
    }
    return null;
  })();

  return (
    <Flex
      gap={token.marginSM}
      align="center"
      data-testid="upload-row"
      data-state={entry.state}
      style={{
        padding: `${String(token.paddingSM)}px ${String(token.padding)}px`,
        borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
      }}
    >
      <FileTypeIcon
        contentType={entry.contentType === "" ? "application/octet-stream" : entry.contentType}
        size={32}
      />
      <Flex vertical gap={6} style={{ flex: 1, minWidth: 0 }}>
        <Flex justify="space-between" gap={token.marginSM}>
          <Typography.Text strong ellipsis style={{ minWidth: 0 }}>
            <UserText>{entry.relativePath === "" ? entry.name : entry.relativePath}</UserText>
          </Typography.Text>
          <Typography.Text type="secondary" style={{ flex: "none", fontSize: token.fontSizeSM }}>
            {formatBytes(entry.size, i18n.language)}
          </Typography.Text>
        </Flex>
        <Flex justify="space-between" align="center" gap={token.marginSM}>
          <Typography.Text
            style={{
              minWidth: 0,
              fontSize: token.fontSizeSM,
              color:
                entry.state === "done" || entry.state === "error" ? tone : token.colorTextSecondary,
              display: "inline-flex",
              alignItems: "center",
              gap: 4,
            }}
          >
            {entry.state === "done" ? (
              <IconCircleCheckFilled {...ICON} width={14} height={14} />
            ) : null}
            {status}
          </Typography.Text>
          {entry.state === "canceled" ? null : (
            <Typography.Text
              type="secondary"
              style={{
                flex: "none",
                fontSize: token.fontSizeSM,
                fontVariantNumeric: "tabular-nums",
              }}
            >
              {new Intl.NumberFormat(i18n.language, {
                style: "percent",
                maximumFractionDigits: 1,
              }).format(Math.floor(percent * 10) / 1000)}
            </Typography.Text>
          )}
        </Flex>
        {entry.state === "canceled" ? null : <Bar percent={percent} color={tone} />}
      </Flex>
      <Flex gap={2} style={{ flex: "none" }}>
        {action}
        {settled
          ? null
          : button(t("upload.cancel", { name: entry.name }), <IconX {...ICON} />, () => {
              actions.onCancel(entry.key);
            })}
      </Flex>
    </Flex>
  );
}

/**
 * The upload list of the files dialog and the public receive page: a summary
 * strip, one row per file, and while bytes move a footer with the amount sent,
 * the speed and the time left.
 */
export function UploadList({
  entries,
  testId,
  maxHeight = 360,
  ...actions
}: UploadListActions & {
  entries: readonly UploadEntry[];
  testId: string;
  maxHeight?: number;
}) {
  const { t, i18n } = useTranslation("common");
  const { token } = theme.useToken();
  const totals = totalsOf(entries);
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  const strip = {
    padding: `${String(token.paddingXS)}px ${String(token.padding)}px`,
    background: token.colorFillQuaternary,
    fontSize: token.fontSizeSM,
  };

  return (
    <div
      data-testid={testId}
      style={{
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG,
        overflow: "hidden",
      }}
    >
      <Flex
        justify="space-between"
        gap={token.marginSM}
        style={{
          ...strip,
          borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        }}
      >
        <Typography.Text strong style={{ fontSize: token.fontSizeSM }}>
          {t("upload.summary", { done: totals.done, total: totals.files })}
        </Typography.Text>
        <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
          {t("upload.total", { size: size(totals.bytes) })}
        </Typography.Text>
      </Flex>
      <div style={{ maxHeight, overflowY: "auto", marginBottom: -1 }}>
        {entries.map((entry) => (
          <Row key={entry.key} entry={entry} actions={actions} />
        ))}
      </div>
      {totals.active === 0 ? null : (
        <div
          data-testid="upload-totals"
          style={{
            ...strip,
            display: "grid",
            gridTemplateColumns: "1fr auto 1fr",
            alignItems: "center",
            gap: token.marginSM,
            borderTop: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
            color: token.colorTextSecondary,
            fontVariantNumeric: "tabular-nums",
          }}
        >
          <span>{`${size(totals.sent)} / ${size(totals.bytes)}`}</span>
          <span style={{ textAlign: "center" }}>
            {totals.speed > 0 ? t("upload.speed", { size: size(totals.speed) }) : null}
          </span>
          <span style={{ textAlign: "end", color: token.colorSuccess, fontWeight: 500 }}>
            {totals.eta === null
              ? null
              : t("upload.eta", { time: formatDuration(totals.eta, i18n.language) })}
          </span>
        </div>
      )}
    </div>
  );
}
