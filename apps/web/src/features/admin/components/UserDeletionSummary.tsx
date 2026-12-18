import { Flex, Skeleton, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import type { UserDeletionImpact } from "../types";
import { type Fact, FactList } from "./FactList";

interface UserDeletionSummaryProps {
  /** `undefined` while the figures are read. */
  impact: UserDeletionImpact | undefined;
  error: unknown;
}

/** What deleting a user removes: counts and sizes only, never file names. */
export function UserDeletionSummary({ impact, error }: UserDeletionSummaryProps) {
  const { t, i18n } = useTranslation("admin");
  const { token } = theme.useToken();
  if (error !== null) {
    return <ErrorAlert error={error} />;
  }
  if (impact === undefined) {
    return <Skeleton active title={false} paragraph={{ rows: 5 }} />;
  }
  const withSize = (count: number, bytes: number) =>
    count === 0 ? "0" : `${String(count)} (${formatBytes(bytes, i18n.language)})`;
  const withActive = (total: number, active: number) =>
    active === 0 ? String(total) : t("detail.danger.delete.withActive", { total, active });
  const facts: Fact[] = [
    {
      key: "files",
      label: t("detail.storage.files"),
      value: withSize(impact.files, impact.fileBytes),
    },
    { key: "folders", label: t("detail.danger.delete.folders"), value: String(impact.folders) },
    {
      key: "received",
      label: t("detail.storage.receivedFiles"),
      value: withSize(impact.receivedFiles, impact.receivedBytes),
    },
    {
      key: "shares",
      label: t("detail.storage.shares"),
      value: withActive(impact.shares, impact.activeShares),
    },
    {
      key: "receiveLinks",
      label: t("detail.storage.reverseShares"),
      value: withActive(impact.receiveLinks, impact.activeReceiveLinks),
    },
  ];
  if (impact.pendingInvites > 0) {
    facts.push({
      key: "invites",
      label: t("detail.danger.delete.pendingInvites"),
      value: String(impact.pendingInvites),
    });
  }
  return (
    <Flex vertical gap={token.margin} data-testid="user-deletion-summary">
      <Typography.Text>{t("detail.danger.delete.summary")}</Typography.Text>
      <FactList facts={facts} />
    </Flex>
  );
}
