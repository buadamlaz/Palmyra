import {
  IconCircleCheckFilled,
  IconCloudUpload,
  IconPlayerPause,
  IconPlayerPlay,
  IconRefresh,
  IconX,
} from "@tabler/icons-react";
import { Button, Flex, Modal, theme, Typography, Upload } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useErrorMessage } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { useUsageLimits } from "../api/queries";
import { ItemIcon } from "../components/fileKinds";
import { type UploadEntry, uploads } from "./manager";
import { formatDuration, totalsOf, useUploads } from "./useUploads";
import { UserText } from "../../../shared/ui/UserText";
import { DialogTitle } from "../../../shared/ui/DialogTitle";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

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
  const { t } = useTranslation("files");
  const message = useErrorMessage(error);
  return <>{error === "unsupported" ? t("upload.unsupported") : message}</>;
}

function Row({ entry }: { entry: UploadEntry }) {
  const { t, i18n } = useTranslation("files");
  const { token } = theme.useToken();
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  const percent =
    entry.size === 0 ? (entry.state === "done" ? 100 : 0) : (entry.sent / entry.size) * 100;
  const left = entry.speed > 0 ? (entry.size - entry.sent) / entry.speed : null;

  const status = (() => {
    switch (entry.state) {
      case "preparing":
        return t("upload.state.preparing");
      case "queued":
        return t("upload.state.queued");
      case "uploading":
        return [
          `${size(entry.sent)} / ${size(entry.size)}`,
          ...(entry.speed > 0 ? [t("upload.speed", { size: size(entry.speed) })] : []),
          ...(left === null
            ? []
            : [t("upload.eta", { time: formatDuration(left, i18n.language) })]),
        ].join(" · ");
      case "retrying":
        return t("upload.state.retrying");
      case "paused":
        return `${t("upload.state.paused")} · ${size(entry.sent)} / ${size(entry.size)}`;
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

  const action = (() => {
    if (entry.state === "uploading" || entry.state === "queued" || entry.state === "retrying") {
      return (
        <Button
          type="text"
          size="small"
          icon={<IconPlayerPause {...ICON} />}
          aria-label={t("upload.pause", { name: entry.name })}
          title={t("upload.pause", { name: entry.name })}
          onClick={() => {
            uploads.pause(entry.key);
          }}
        />
      );
    }
    if (entry.state === "paused") {
      return (
        <Button
          type="text"
          size="small"
          icon={<IconPlayerPlay {...ICON} />}
          aria-label={t("upload.resume", { name: entry.name })}
          title={t("upload.resume", { name: entry.name })}
          onClick={() => {
            uploads.resume(entry.key);
          }}
        />
      );
    }
    if (entry.state === "error" && entry.error !== "unsupported") {
      return (
        <Button
          type="text"
          size="small"
          icon={<IconRefresh {...ICON} />}
          aria-label={t("upload.retry", { name: entry.name })}
          title={t("upload.retry", { name: entry.name })}
          onClick={() => {
            uploads.resume(entry.key);
          }}
        />
      );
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
      <ItemIcon
        item={{
          kind: "file",
          id: entry.key,
          name: entry.name,
          contentType: entry.contentType,
          sizeBytes: entry.size,
          description: null,
          folderId: null,
          createdAt: "",
          updatedAt: "",
        }}
      />
      <Flex vertical gap={6} style={{ flex: 1, minWidth: 0 }}>
        <Flex justify="space-between" gap={token.marginSM}>
          <Typography.Text strong ellipsis style={{ minWidth: 0 }}>
            <UserText>{entry.name}</UserText>
          </Typography.Text>
          <Typography.Text type="secondary" style={{ flex: "none", fontSize: token.fontSizeSM }}>
            {size(entry.size)}
          </Typography.Text>
        </Flex>
        {entry.state === "done" || entry.state === "canceled" ? null : (
          <Bar percent={percent} color={tone} />
        )}
        <Typography.Text
          style={{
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
      </Flex>
      <Flex gap={2} style={{ flex: "none" }}>
        {action}
        {entry.state === "done" || entry.state === "canceled" ? null : (
          <Button
            type="text"
            size="small"
            icon={<IconX {...ICON} />}
            aria-label={t("upload.cancel", { name: entry.name })}
            title={t("upload.cancel", { name: entry.name })}
            onClick={() => {
              uploads.cancel(entry.key);
            }}
          />
        )}
      </Flex>
    </Flex>
  );
}

/** The upload dialog of the design package: drop zone, then one row per file. */
export function UploadModal() {
  const { t, i18n } = useTranslation("files");
  const usage = useUsageLimits();
  const maxFileBytes = usage.data?.effectiveMaxFileSizeBytes ?? null;
  const { token } = theme.useToken();
  const { entries, open, target } = useUploads();
  const totals = totalsOf(entries);
  const running = entries.some((entry) =>
    ["uploading", "queued", "retrying"].includes(entry.state),
  );
  const paused = entries.some((entry) => entry.state === "paused");
  // The same cue as dropping onto the My Files page: a green tint and a hint.
  const [dragging, setDragging] = useState(false);

  return (
    <Modal
      open={open}
      title={
        <DialogTitle icon={IconCloudUpload} subtitle={t("upload.target", { path: target.label })}>
          {t("upload.title")}
        </DialogTitle>
      }
      width={640}
      onCancel={() => {
        uploads.closePanel();
      }}
      destroyOnHidden
      footer={
        <Flex justify="space-between" gap={token.marginSM} wrap>
          <Flex gap={token.marginXS}>
            {running ? (
              <Button
                icon={<IconPlayerPause {...ICON} />}
                onClick={() => {
                  uploads.pauseAll();
                }}
              >
                {t("upload.pauseAll")}
              </Button>
            ) : paused ? (
              <Button
                icon={<IconPlayerPlay {...ICON} />}
                onClick={() => {
                  uploads.resumeAll();
                }}
              >
                {t("upload.resumeAll")}
              </Button>
            ) : null}
          </Flex>
          <Flex gap={token.marginXS}>
            {totals.active > 0 ? (
              <Button
                onClick={() => {
                  uploads.closePanel();
                }}
              >
                {t("upload.background")}
              </Button>
            ) : null}
            <Button
              type="primary"
              onClick={() => {
                if (totals.active === 0) {
                  uploads.clearFinished();
                }
                uploads.closePanel();
              }}
            >
              {t("upload.done")}
            </Button>
          </Flex>
        </Flex>
      }
    >
      <Flex vertical gap={token.margin}>
        <div
          data-testid="upload-dropzone"
          data-dragging={dragging}
          style={{ position: "relative", borderRadius: token.borderRadiusLG }}
          onDragOver={(event) => {
            if (event.dataTransfer.types.includes("Files")) {
              setDragging(true);
            }
          }}
          onDragLeave={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
              setDragging(false);
            }
          }}
          onDropCapture={() => {
            setDragging(false);
          }}
        >
          <Upload.Dragger
            multiple
            showUploadList={false}
            beforeUpload={(file, batch) => {
              if (file === batch[0]) {
                void uploads.add(batch, target);
              }
              return Upload.LIST_IGNORE;
            }}
          >
            <Flex vertical align="center" gap={token.marginXS} style={{ padding: token.paddingSM }}>
              <span
                style={{
                  display: "inline-grid",
                  placeItems: "center",
                  width: 48,
                  height: 48,
                  borderRadius: "50%",
                  background: token.colorPrimaryBg,
                  color: token.colorPrimary,
                }}
              >
                <IconCloudUpload aria-hidden="true" focusable="false" width={26} height={26} />
              </span>
              <Typography.Text strong>{t("upload.drop")}</Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {maxFileBytes === null
                  ? t("upload.resumable")
                  : `${t("upload.limit", { size: formatBytes(maxFileBytes, i18n.language) })} · ${t("upload.resumable")}`}
              </Typography.Text>
            </Flex>
          </Upload.Dragger>
          {dragging ? (
            <Flex
              align="center"
              justify="center"
              style={{
                position: "absolute",
                inset: 0,
                borderRadius: token.borderRadiusLG,
                border: `2px dashed ${token.colorPrimary}`,
                background: token.colorPrimaryBg,
                pointerEvents: "none",
              }}
            >
              <Flex vertical align="center" gap={token.marginXS}>
                <IconCloudUpload
                  aria-hidden="true"
                  focusable="false"
                  width={32}
                  height={32}
                  color={token.colorPrimary}
                />
                <Typography.Text strong style={{ color: token.colorPrimaryText }}>
                  {t("upload.dropPage")}
                </Typography.Text>
              </Flex>
            </Flex>
          ) : null}
        </div>
        {entries.length > 0 ? (
          <div
            data-testid="upload-list"
            style={{
              border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
              borderRadius: token.borderRadiusLG,
              overflow: "hidden",
            }}
          >
            <Flex
              justify="space-between"
              style={{
                padding: `${String(token.paddingXS)}px ${String(token.padding)}px`,
                background: token.colorFillQuaternary,
                borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
                fontSize: token.fontSizeSM,
              }}
            >
              <Typography.Text strong style={{ fontSize: token.fontSizeSM }}>
                {t("upload.summary", { done: totals.done, total: totals.files })}
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {formatBytes(totals.bytes, i18n.language)}
              </Typography.Text>
            </Flex>
            <div style={{ maxHeight: 360, overflowY: "auto", marginBottom: -1 }}>
              {entries.map((entry) => (
                <Row key={entry.key} entry={entry} />
              ))}
            </div>
          </div>
        ) : null}
      </Flex>
    </Modal>
  );
}
