import { Button, Flex, Modal, theme, Typography } from "antd";
import { IconHistory } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { formatLongDateTime, formatRelativeTime } from "../../../shared/format/dateTime";
import { summarizeUserAgent } from "../../../shared/format/userAgent";
import { DialogTitle } from "../../../shared/ui/DialogTitle";
import { scrollingModalBody } from "../../../shared/ui/modalBody";
import { NoValue } from "../../../shared/ui/NoValue";
import { UserText } from "../../../shared/ui/UserText";
import type { AuditEvent } from "../types";
import { GroupTag, ResultTag } from "./AuditTags";
import { useAuditText } from "./auditText";
import { type Fact, FactList } from "./FactList";
import { RoleTag } from "./UserTags";

/** A recorded value as text: strings as they are, anything else as compact JSON. */
function metadataText(value: unknown): string {
  return typeof value === "string" ? value : JSON.stringify(value);
}

function Code({ value }: { value: string | null }) {
  return value === null ? (
    <NoValue />
  ) : (
    <Typography.Text code>
      <bdi dir="ltr">{value}</bdi>
    </Typography.Text>
  );
}

function useBrowserLabel(userAgent: string | null): string | null {
  const { t } = useTranslation("admin");
  const { browser, system } = summarizeUserAgent(userAgent);
  if (browser !== null && system !== null) {
    return t("audit.detail.browserOnSystem", { browser, system });
  }
  return browser ?? system ?? userAgent;
}

interface AuditDetailModalProps {
  event: AuditEvent | null;
  onClose: () => void;
}

/** Everything recorded about one event; secrets are never part of it. */
export function AuditDetailModal({ event, onClose }: AuditDetailModalProps) {
  const { t } = useTranslation("admin");
  const text = useAuditText();
  return (
    <Modal
      open={event !== null}
      onCancel={onClose}
      width={640}
      centered
      styles={{ body: scrollingModalBody(220) }}
      title={
        <DialogTitle
          icon={IconHistory}
          {...(event === null ? {} : { subtitle: <ResultTag result={event.result} /> })}
        >
          {event === null ? null : text.action(event.action)}
        </DialogTitle>
      }
      footer={
        <Button type="primary" onClick={onClose}>
          {t("audit.detail.close")}
        </Button>
      }
      destroyOnHidden
    >
      {event === null ? null : <AuditDetails event={event} />}
    </Modal>
  );
}

function AuditDetails({ event }: { event: AuditEvent }) {
  const { t, i18n } = useTranslation("admin");
  const { token } = theme.useToken();
  const text = useAuditText();
  const browser = useBrowserLabel(event.userAgent);
  const metadata = Object.entries(event.metadata ?? {});

  const facts: Fact[] = [
    {
      key: "time",
      label: t("audit.detail.time"),
      value: (
        <Flex vertical>
          <time dateTime={event.occurredAt}>
            {formatLongDateTime(event.occurredAt, i18n.language)}
          </time>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {formatRelativeTime(event.occurredAt, i18n.language)}
          </Typography.Text>
        </Flex>
      ),
    },
    {
      key: "group",
      label: t("audit.detail.group"),
      value: <GroupTag group={event.group} />,
    },
    {
      key: "username",
      label: t("audit.detail.username"),
      value: (
        <Flex gap={token.marginXS} align="center" wrap>
          <UserText>{text.actor(event)}</UserText>
          {event.actorRole === null ? null : <RoleTag role={event.actorRole} />}
        </Flex>
      ),
    },
    {
      key: "target",
      label: t("audit.detail.target"),
      value:
        event.targetType === null && event.targetLabel === null ? (
          <NoValue />
        ) : (
          <Flex vertical>
            {event.targetLabel === null ? null : <UserText>{event.targetLabel}</UserText>}
            {event.targetType === null ? null : (
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {text.target(event.targetType)}
              </Typography.Text>
            )}
          </Flex>
        ),
    },
    {
      key: "ip",
      label: t("audit.detail.ip"),
      value: event.clientIp === null ? <NoValue /> : <bdi dir="ltr">{event.clientIp}</bdi>,
    },
    {
      key: "browser",
      label: t("audit.detail.browser"),
      value: browser === null ? <NoValue /> : <UserText>{browser}</UserText>,
    },
    {
      key: "requestId",
      label: t("audit.detail.requestId"),
      value: <Code value={event.requestId} />,
    },
    ...(event.errorCode === null
      ? []
      : [
          {
            key: "errorCode",
            label: t("audit.detail.errorCode"),
            value: <Code value={event.errorCode} />,
          },
        ]),
  ];

  return (
    <Flex vertical gap={token.marginLG} data-testid="audit-details">
      <FactList facts={facts} />
      {metadata.length === 0 ? null : (
        <Flex vertical gap={token.marginXS}>
          <Typography.Title level={5} style={{ margin: 0 }}>
            {t("audit.detail.metadata")}
          </Typography.Title>
          <FactList
            facts={metadata.map(([key, value]) => ({
              key: `metadata-${key}`,
              label: key,
              value: <UserText>{metadataText(value)}</UserText>,
            }))}
          />
        </Flex>
      )}
    </Flex>
  );
}
