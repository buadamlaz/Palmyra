import { IconRefresh } from "@tabler/icons-react";
import { useEffect, useRef } from "react";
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

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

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

/** Scrolls a new error alert into view and focuses it when a click left
 * the focus on a button (or nowhere); typing in a field keeps its focus. */
function revealAlert(element: HTMLDivElement | null) {
  if (element === null) {
    return;
  }
  if (typeof element.scrollIntoView === "function") {
    const reduce =
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    element.scrollIntoView({ block: "nearest", behavior: reduce ? "auto" : "smooth" });
  }
  const active = document.activeElement;
  if (active === null || active === document.body || active instanceof HTMLButtonElement) {
    element.focus({ preventScroll: true });
  }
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
  const box = useRef<HTMLDivElement>(null);
  // An error shown far from the button that caused it looks like nothing
  // happened: bring it into view, and move focus to it after a click.
  useEffect(() => {
    revealAlert(box.current);
  }, []);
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
    <div ref={box} tabIndex={-1} style={{ outline: "none" }}>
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
                <Button icon={<IconRefresh {...ICON} />} size="small" onClick={onRetry}>
                  {t("details.retry")}
                </Button>
              ),
            })}
      />
    </div>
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
