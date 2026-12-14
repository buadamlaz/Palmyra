import { IconCloudUpload, IconPhotoOff, IconTrash } from "@tabler/icons-react";
import { Alert, Button, Flex, theme, Typography } from "antd";
import type { TFunction } from "i18next";
import { type ChangeEvent, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { FormActions } from "../../../shared/ui/FormActions";
import { brandingAssetUrl, useBrandingRevision } from "../../../shared/api/brandingRevision";
import { ApiError } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import {
  dimensionProblemOf,
  LOGO_MAX_BYTES,
  LOGO_MAX_PIXELS,
  LOGO_MEDIA_TYPES,
  LOGO_MIN_PIXELS,
  LOGO_PREVIEW_URL,
  type LogoProblem,
  logoProblemOf,
  readImageSize,
  useBranding,
  useResetLogo,
  useUploadLogo,
} from "../api/branding";
import { FeedbackAlerts, useActionFeedback } from "./ActionFeedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { detailNumber, detailText } from "./feedback";
import { Section } from "./Section";

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;
const PREVIEW_SIZE = 64;

/** The server's image rejections, as the same problems the form finds itself. */
export function logoProblemFromError(error: unknown): LogoProblem | null {
  if (!(error instanceof ApiError)) {
    return null;
  }
  switch (error.code) {
    case "UNSUPPORTED_MEDIA_TYPE":
      return { kind: "type" };
    case "BRANDING_IMAGE_TOO_LARGE":
      return { kind: "size", maxBytes: detailNumber(error, "maxBytes") ?? LOGO_MAX_BYTES };
    case "BRANDING_IMAGE_DIMENSIONS_INVALID":
      return {
        kind: "dimensions",
        width: detailNumber(error, "width") ?? 0,
        height: detailNumber(error, "height") ?? 0,
        min: detailNumber(error, "minPixels") ?? LOGO_MIN_PIXELS,
        max: detailNumber(error, "maxPixels") ?? LOGO_MAX_PIXELS,
      };
    case "BRANDING_IMAGE_INVALID": {
      const detected = detailText(error, "detected");
      if (detailText(error, "reason") === "type_mismatch") {
        return detected === null ? { kind: "type" } : { kind: "typeMismatch", detected };
      }
      return { kind: "unreadable" };
    }
    default:
      return null;
  }
}

function problemText(problem: LogoProblem, t: TFunction<"admin">, language: string): string {
  switch (problem.kind) {
    case "size":
      return t("settings.logo.errors.size", { max: formatBytes(problem.maxBytes, language) });
    case "typeMismatch":
      return t("settings.logo.errors.typeMismatch", { detected: problem.detected });
    case "dimensions":
      return t("settings.logo.errors.dimensions", {
        width: problem.width,
        height: problem.height,
        min: problem.min,
        max: problem.max,
      });
    default:
      return t(`settings.logo.errors.${problem.kind}`);
  }
}

/**
 * The instance logo: a preview, an upload and a way back to the bundled
 * default. The logo is also the favicon, so both change together.
 */
export function LogoSettings() {
  const { t, i18n } = useTranslation("admin");
  const { token } = theme.useToken();
  const inputId = useId();
  const input = useRef<HTMLInputElement>(null);
  const branding = useBranding();
  const upload = useUploadLogo();
  const reset = useResetLogo();
  const feedback = useActionFeedback<"uploaded" | "restored">();
  const [problem, setProblem] = useState<LogoProblem | null>(null);
  const [checking, setChecking] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const revision = useBrandingRevision();
  const preview = brandingAssetUrl(branding.data?.logoUrl ?? LOGO_PREVIEW_URL, revision);
  const [failedPreview, setFailedPreview] = useState<string | null>(null);
  const busy = checking || upload.isPending || reset.isPending;
  const custom = branding.data?.logoMode === "custom";

  async function choose(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    // The same file can be chosen again after a failed upload.
    event.target.value = "";
    if (file === undefined || busy) {
      return;
    }
    feedback.clear();
    let found = logoProblemOf(file);
    if (found === null) {
      setChecking(true);
      const size = await readImageSize(file);
      setChecking(false);
      if (size === "unreadable") {
        found = { kind: "unreadable" };
      } else if (size !== null) {
        found = dimensionProblemOf(size.width, size.height);
      }
    }
    setProblem(found);
    if (found !== null) {
      return;
    }
    upload.mutate(file, {
      onSuccess: () => {
        feedback.succeed("uploaded");
      },
      onError: (error) => {
        const rejected = logoProblemFromError(error);
        if (rejected === null) {
          feedback.fail(error);
        } else {
          setProblem(rejected);
        }
      },
    });
  }

  function restore() {
    feedback.clear();
    setProblem(null);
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
      title={t("settings.logo.title")}
      description={t("settings.logo.description")}
      testId="settings-logo"
    >
      <Flex vertical gap={token.marginSM}>
        <FeedbackAlerts feedback={feedback} noticeKey={(notice) => `settings.logo.${notice}`} />
        {problem === null ? null : (
          <Alert
            type="error"
            showIcon
            role="alert"
            data-testid="logo-problem"
            title={problemText(problem, t, i18n.language)}
          />
        )}
        <Flex align="center" gap={token.margin} wrap>
          <Flex
            align="center"
            justify="center"
            data-testid="logo-preview"
            style={{
              width: PREVIEW_SIZE,
              height: PREVIEW_SIZE,
              flex: "none",
              border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
              borderRadius: token.borderRadiusLG,
              background: token.colorFillQuaternary,
              color: token.colorTextTertiary,
              fontSize: token.fontSizeHeading3,
            }}
          >
            {failedPreview === preview ? (
              <IconPhotoOff {...ICON} />
            ) : (
              <img
                src={preview}
                alt={t("settings.logo.preview")}
                width={PREVIEW_SIZE - token.paddingSM * 2}
                height={PREVIEW_SIZE - token.paddingSM * 2}
                style={{ objectFit: "contain" }}
                onError={() => {
                  setFailedPreview(preview);
                }}
              />
            )}
          </Flex>
          <Flex vertical gap={token.marginXXS} style={{ minWidth: 0, flex: "1 1 240px" }}>
            <FormActions>
              <input
                ref={input}
                id={inputId}
                type="file"
                accept={LOGO_MEDIA_TYPES.join(",")}
                hidden
                aria-label={t("settings.logo.upload")}
                data-testid="logo-file"
                onChange={(event) => {
                  void choose(event);
                }}
              />
              <Button
                icon={<IconCloudUpload {...ICON} />}
                loading={checking || upload.isPending}
                disabled={reset.isPending}
                onClick={() => {
                  input.current?.click();
                }}
              >
                {t("settings.logo.upload")}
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
                  {t("settings.logo.reset")}
                </Button>
              ) : null}
            </FormActions>
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {t("settings.logo.uploadHint")}
            </Typography.Text>
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {t("settings.logo.faviconHint")}
            </Typography.Text>
          </Flex>
        </Flex>
      </Flex>
      <ConfirmDialog
        open={confirming}
        title={t("settings.logo.resetDialog.title")}
        icon={IconPhotoOff}
        description={
          <Typography.Text>{t("settings.logo.resetDialog.description")}</Typography.Text>
        }
        confirmLabel={t("settings.logo.resetDialog.confirm")}
        loading={reset.isPending}
        onCancel={() => {
          setConfirming(false);
        }}
        onConfirm={restore}
      />
    </Section>
  );
}
