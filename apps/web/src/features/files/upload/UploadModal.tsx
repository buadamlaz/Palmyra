import { IconCloudUpload, IconPlayerPause, IconPlayerPlay } from "@tabler/icons-react";
import { Button, Flex, Modal, theme } from "antd";
import { useTranslation } from "react-i18next";
import { formatBytes } from "../../../shared/format/bytes";
import { useUsageLimits } from "../api/queries";
import { uploads } from "./manager";
import { useUploads } from "./useUploads";
import { totalsOf } from "../../../shared/upload/totals";
import { DialogTitle } from "../../../shared/ui/DialogTitle";
import { UploadList } from "../../../shared/upload/UploadList";
import { UploadPicker } from "../../../shared/upload/UploadPicker";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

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
        <UploadPicker
          testId="upload-dropzone"
          hint={
            maxFileBytes === null
              ? t("upload.resumable")
              : `${t("upload.limit", { size: formatBytes(maxFileBytes, i18n.language) })} · ${t("upload.resumable")}`
          }
          onPick={(picked) => {
            void uploads.add(picked, target);
          }}
        />
        {entries.length > 0 ? (
          <UploadList
            testId="upload-list"
            entries={entries}
            onPause={(key) => {
              uploads.pause(key);
            }}
            onResume={(key) => {
              uploads.resume(key);
            }}
            onRetry={(key) => {
              uploads.resume(key);
            }}
            onCancel={(key) => {
              uploads.cancel(key);
            }}
          />
        ) : null}
      </Flex>
    </Modal>
  );
}
