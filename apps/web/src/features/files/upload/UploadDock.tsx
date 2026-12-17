import { IconCircleCheckFilled, IconCloudUpload, IconX } from "@tabler/icons-react";
import { Button, Flex, Grid, message, theme, Typography } from "antd";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { uploads } from "./manager";
import { useUploadLifecycle, useUploads } from "./useUploads";
import { formatDuration, totalsOf } from "../../../shared/upload/totals";

const ICON = { "aria-hidden": true, focusable: "false", width: 18, height: 18 } as const;

/**
 * The minimised upload panel of the design package: it follows the user
 * around the app while files go up in the background.
 */
export function UploadDock() {
  const { t, i18n } = useTranslation("files");
  const { token } = theme.useToken();
  const screens = Grid.useBreakpoint();
  const { entries, open } = useUploads();
  const totals = totalsOf(entries);
  useUploadLifecycle(totals.active > 0);
  const [toast, toastHolder] = message.useMessage();
  useEffect(
    () =>
      uploads.onFilesRenamed((names) => {
        for (const name of names) {
          void toast.info(t("name.renamed", { name }));
        }
      }),
    [toast, t],
  );

  if (open || totals.files === 0) {
    return toastHolder;
  }
  const percent = totals.bytes === 0 ? 100 : Math.round((totals.sent / totals.bytes) * 100);
  const finished = totals.active === 0;
  const phone = screens.md !== true;

  return (
    <>
      {toastHolder}
      <Flex
        role="status"
        data-testid="upload-dock"
        vertical
        gap={token.marginXS}
        style={{
          position: "fixed",
          insetInlineEnd: token.marginLG,
          bottom: phone ? 72 : token.marginLG,
          zIndex: 900,
          width: 320,
          maxWidth: `calc(100vw - ${String(token.marginLG * 2)}px)`,
          padding: token.paddingSM,
          background: token.colorBgElevated,
          border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
          borderRadius: token.borderRadiusLG,
          boxShadow: token.boxShadowSecondary,
        }}
      >
        <Flex align="center" gap={token.marginSM}>
          <span
            style={{
              display: "inline-grid",
              placeItems: "center",
              width: 32,
              height: 32,
              flex: "none",
              borderRadius: token.borderRadius,
              background: token.colorPrimaryBg,
              color: finished && totals.failed === 0 ? token.colorSuccess : token.colorPrimary,
            }}
          >
            {finished ? <IconCircleCheckFilled {...ICON} /> : <IconCloudUpload {...ICON} />}
          </span>
          <Flex vertical style={{ flex: 1, minWidth: 0 }}>
            <Typography.Text strong ellipsis>
              {finished
                ? t("upload.dock.done", { n: totals.done, count: totals.done })
                : t("upload.dock.active", {
                    n: totals.active,
                    count: totals.active,
                    percent: new Intl.NumberFormat(i18n.language, { style: "percent" }).format(
                      percent / 100,
                    ),
                  })}
            </Typography.Text>
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }} ellipsis>
              {finished
                ? totals.failed > 0
                  ? t("upload.dock.failed", { n: totals.failed, count: totals.failed })
                  : t("upload.state.done", { ns: "common" })
                : totals.eta === null
                  ? t("upload.state.queued", { ns: "common" })
                  : t("upload.dock.eta", { time: formatDuration(totals.eta, i18n.language) })}
            </Typography.Text>
          </Flex>
          <Button
            size="small"
            onClick={() => {
              uploads.openPanel();
            }}
          >
            {t("upload.dock.open")}
          </Button>
          {finished ? (
            <Button
              type="text"
              size="small"
              icon={<IconX {...ICON} width={16} height={16} />}
              aria-label={t("upload.dock.close")}
              onClick={() => {
                uploads.clearFinished();
              }}
            />
          ) : null}
        </Flex>
        {finished ? null : (
          <div
            style={{
              height: 4,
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
                background: token.colorPrimary,
                transition: "width .3s",
              }}
            />
          </div>
        )}
      </Flex>
    </>
  );
}
