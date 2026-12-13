import { Alert, Flex, Typography } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { reportable } from "./feedback";

export interface ActionFeedback<Notice extends string> {
  failure: unknown;
  notice: Notice | null;
  clear: () => void;
  fail: (error: unknown) => void;
  succeed: (notice: Notice) => void;
}

export function useActionFeedback<Notice extends string>(): ActionFeedback<Notice> {
  const [failure, setFailure] = useState<unknown>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  return {
    failure,
    notice,
    clear: () => {
      setFailure(null);
      setNotice(null);
    },
    fail: (error) => {
      setNotice(null);
      setFailure(reportable(error));
    },
    succeed: (next) => {
      setFailure(null);
      setNotice(next);
    },
  };
}

interface FeedbackAlertsProps<Notice extends string> {
  feedback: ActionFeedback<Notice>;
  /** Omitted when the notice shows in the action row (SavedStatus) instead. */
  noticeKey?: (notice: Notice) => string;
}

export function FeedbackAlerts<Notice extends string>({
  feedback,
  noticeKey,
}: FeedbackAlertsProps<Notice>) {
  const { t } = useTranslation("admin");
  const notice = noticeKey === undefined ? null : feedback.notice;
  if (feedback.failure === null && notice === null) {
    return null;
  }
  return (
    <Flex vertical gap={8}>
      {feedback.failure === null ? null : <ErrorAlert error={feedback.failure} />}
      {notice === null || noticeKey === undefined ? null : (
        <Alert type="success" showIcon role="status" title={t(noticeKey(notice))} />
      )}
    </Flex>
  );
}

interface SavedStatusProps {
  /** Only whether a success notice is showing matters here. */
  feedback: Pick<ActionFeedback<string>, "notice">;
  /** The form has changes again: the last "saved" no longer describes it. */
  dirty: boolean;
  noticeKey: string;
}

/**
 * "Saved" beside the save button, as on the profile page: no banner that
 * pushes the form down, and it disappears as soon as the form is edited again.
 */
export function SavedStatus({ feedback, dirty, noticeKey }: SavedStatusProps) {
  const { t } = useTranslation("admin");
  return (
    <Typography.Text type="success" role="status">
      {feedback.notice === null || dirty ? null : t(noticeKey)}
    </Typography.Text>
  );
}
