import { IconCloudUpload, IconPhotoOff, IconTrash } from "@tabler/icons-react";
import { Alert, Button, Flex, theme, Typography } from "antd";
import { type ChangeEvent, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { brandingAssetUrl, useBrandingRevision } from "../../../shared/api/brandingRevision";
import { FormActions } from "../../../shared/ui/FormActions";
import { COVER_PREVIEW_URL, useBranding, useResetCover, useUploadCover } from "../api/branding";
import { FeedbackAlerts, useActionFeedback } from "./ActionFeedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { COVER_HEIGHT, COVER_WIDTH, renderCover } from "./coverImage";
import { Section } from "./Section";

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;
const PREVIEW_WIDTH = 320;

/**
 * The link-card picture: the uploaded one or, without one, the bundled
 * default. Any picture is cropped and converted here before it is sent.
 */
export function CoverSettings() {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const inputId = useId();
  const input = useRef<HTMLInputElement>(null);
  const branding = useBranding();
  const upload = useUploadCover();
  const reset = useResetCover();
  const feedback = useActionFeedback<"uploaded" | "restored">();
  const [unreadable, setUnreadable] = useState(false);
  const [converting, setConverting] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const revision = useBrandingRevision();
  const preview = brandingAssetUrl(branding.data?.coverUrl ?? COVER_PREVIEW_URL, revision);
  const busy = converting || upload.isPending || reset.isPending;
  const custom = branding.data?.coverMode === "custom";

  async function choose(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    // The same file can be chosen again after a failed upload.
    event.target.value = "";
    if (file === undefined || busy) {
      return;
    }
    feedback.clear();
    setConverting(true);
    const cover = await renderCover(file);
    setConverting(false);
    setUnreadable(cover === null);
    if (cover === null) {
      return;
    }
    upload.mutate(cover, {
      onSuccess: () => {
        feedback.succeed("uploaded");
      },
      onError: feedback.fail,
    });
  }

  function restore() {
    feedback.clear();
    setUnreadable(false);
    reset.mutate(undefined, {
      onSuccess: () => {
        setConfirming(false);
        feedback.succeed("restored");
      },
      onError: (error) => {
        setConfirming(false);
        feedback.fail(error);
      },
    });
  }

  return (
    <Section
      title={t("settings.cover.title")}
      description={t("settings.cover.description")}
      testId="settings-cover"
    >
      <Flex vertical gap={token.marginSM}>
        <FeedbackAlerts feedback={feedback} noticeKey={(notice) => `settings.cover.${notice}`} />
        {unreadable ? (
          <Alert
            type="error"
            showIcon
            role="alert"
            data-testid="cover-problem"
            title={t("settings.logo.errors.unreadable")}
          />
        ) : null}
        <Flex align="center" gap={token.margin} wrap>
          <img
            src={preview}
            alt={t("settings.cover.preview")}
            width={COVER_WIDTH}
            height={COVER_HEIGHT}
            style={{
              width: `min(${String(PREVIEW_WIDTH)}px, 100%)`,
              height: "auto",
              border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
              borderRadius: token.borderRadiusLG,
              background: token.colorFillQuaternary,
            }}
          />
          <Flex vertical gap={token.marginXXS} style={{ minWidth: 0, flex: "1 1 240px" }}>
            <FormActions>
              <input
                ref={input}
                id={inputId}
                type="file"
                accept="image/*"
                hidden
                aria-label={t("settings.cover.upload")}
                data-testid="cover-file"
                onChange={(event) => {
                  void choose(event);
                }}
              />
              <Button
                icon={<IconCloudUpload {...ICON} />}
                loading={converting || upload.isPending}
                disabled={reset.isPending}
                onClick={() => {
                  input.current?.click();
                }}
              >
                {t("settings.cover.upload")}
              </Button>
              {custom ? (
                <Button
                  icon={<IconTrash {...ICON} />}
                  type="text"
                  disabled={busy}
                  onClick={() => {
                    setConfirming(true);
                  }}
                >
                  {t("settings.cover.reset")}
                </Button>
              ) : null}
            </FormActions>
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {t("settings.cover.uploadHint")}
            </Typography.Text>
          </Flex>
        </Flex>
      </Flex>
      <ConfirmDialog
        open={confirming}
        title={t("settings.cover.resetDialog.title")}
        icon={IconPhotoOff}
        description={
          <Typography.Text>{t("settings.cover.resetDialog.description")}</Typography.Text>
        }
        confirmLabel={t("settings.cover.reset")}
        loading={reset.isPending}
        onCancel={() => {
          setConfirming(false);
        }}
        onConfirm={restore}
      />
    </Section>
  );
}
