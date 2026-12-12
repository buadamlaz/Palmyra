import { Alert, Button, Flex, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { ApiError } from "./ApiError";
import {
  presentError,
  RATE_LIMIT_SCOPE_MESSAGES,
  presentErrorCode,
  type PresentedError,
  type ReportedError,
} from "./presentation";

export const ERRORS_NAMESPACE = "errors";

export function useErrorMessage(error: unknown): string {
  const { t } = useTranslation(ERRORS_NAMESPACE);
  return t(presentError(error).presentation.i18nKey);
}

export function RequestId({ requestId }: { requestId: string }) {
  const { t } = useTranslation(ERRORS_NAMESPACE);
  return (
    <Typography.Text type="secondary" copyable={{ text: requestId }} data-request-id={requestId}>
      {t("details.requestId", { requestId })}
    </Typography.Text>
  );
}

export function ErrorTechnicalDetails({ presented }: { presented: PresentedError }) {
  const { t } = useTranslation(ERRORS_NAMESPACE);
  const { presentation, known, code, requestId } = presented;
  const showCode = !known && code !== null;
  const showRequestId = presentation.showRequestId && requestId !== null;
  if (!showCode && !showRequestId) {
    return null;
  }
  return (
    <Flex vertical gap={2} style={{ fontSize: "0.8125rem" }}>
      {showCode ? (
        <Typography.Text type="secondary" data-error-code={code}>
          {t("details.errorCode", { code })}
        </Typography.Text>
      ) : null}
      {showRequestId ? <RequestId requestId={requestId} /> : null}
    </Flex>
  );
}

/** "5 minutes", "1 hour": how long a rate limit still lasts. */
function formatWait(seconds: number, language: string): string {
  const [value, unit] =
    seconds < 60
      ? [Math.max(1, Math.ceil(seconds)), "second"]
      : seconds < 3600
        ? [Math.ceil(seconds / 60), "minute"]
        : [Math.ceil(seconds / 3600), "hour"];
  return new Intl.NumberFormat(language, { style: "unit", unit, unitDisplay: "long" }).format(
    value,
  );
}

function PresentedErrorAlert({
  presented,
  title,
  wait,
  onRetry,
}: {
  presented: PresentedError;
  title?: string;
  wait?: string;
  onRetry?: (() => void) | undefined;
}) {
  const { t } = useTranslation(ERRORS_NAMESPACE);
  if (presented.presentation.silent) {
    return null;
  }
  const detailed = presented.presentation.showRequestId || !presented.known;
  const technical = detailed ? <ErrorTechnicalDetails presented={presented} /> : null;
  const description =
    wait === undefined ? (
      technical
    ) : (
      <Flex vertical gap={2}>
        <span>{t("details.retryAfter", { time: wait })}</span>
        {technical}
      </Flex>
    );
  return (
    <Alert
      role="alert"
      type={presented.presentation.severity}
      showIcon
      title={title ?? t(presented.presentation.i18nKey)}
      {...(description === null ? {} : { description })}
      {...(onRetry === undefined
        ? {}
        : {
            action: (
              <Button size="small" onClick={onRetry}>
                {t("details.retry")}
              </Button>
            ),
          })}
    />
  );
}

/** The error's localized message; `onRetry` adds a "Try again" button for a failed load. */
export function ErrorAlert({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  const { t, i18n } = useTranslation(ERRORS_NAMESPACE);
  const presented = presentError(error);
  if (!(error instanceof ApiError) || error.code !== "RATE_LIMITED") {
    return <PresentedErrorAlert presented={presented} onRetry={onRetry} />;
  }
  const scope = error.details.scope;
  const scoped = typeof scope === "string" ? RATE_LIMIT_SCOPE_MESSAGES[scope] : undefined;
  return (
    <PresentedErrorAlert
      presented={presented}
      onRetry={onRetry}
      {...(scoped === undefined ? {} : { title: t(scoped) })}
      {...(error.retryAfterSeconds === null || error.retryAfterSeconds <= 0
        ? {}
        : { wait: formatWait(error.retryAfterSeconds, i18n.language) })}
    />
  );
}

export function ReportedErrorAlert({ reported }: { reported: ReportedError }) {
  const presented = presentErrorCode(reported.code, reported.requestId);
  return (
    <PresentedErrorAlert
      presented={{ ...presented, presentation: { ...presented.presentation, showRequestId: true } }}
    />
  );
}
