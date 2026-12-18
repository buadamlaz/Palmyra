import { Button, Empty, Flex, Grid, Table, theme, Typography } from "antd";
import type { ColumnsType } from "antd/es/table";
import { useTranslation } from "react-i18next";
import { formatRelativeTime } from "../../../shared/format/dateTime";
import { ActionLink } from "../../../shared/ui/ActionLink";
import { DateTimeText } from "../../../shared/ui/DateTimeText";
import { NoValue } from "../../../shared/ui/NoValue";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { UserText } from "../../../shared/ui/UserText";
import type { AuditEvent } from "../types";
import { GroupTag, ResultTag } from "./AuditTags";
import { useAuditText } from "./auditText";

interface AuditTableProps {
  events: readonly AuditEvent[];
  loading: boolean;
  filtered: boolean;
  onClearFilters: () => void;
  onOpen: (event: AuditEvent) => void;
}

/**
 * The audit log of the design: when, what, who, on what, how it ended and
 * from where. A row opens the event's details; the event name is the
 * keyboard's way in. On a phone the target and the address give way first.
 */
export function AuditTable({ events, loading, filtered, onClearFilters, onOpen }: AuditTableProps) {
  const { t, i18n } = useTranslation("admin");
  const { token } = theme.useToken();
  const text = useAuditText();
  const screens = Grid.useBreakpoint();
  const scrollWidth = screens.xl === true ? 1080 : screens.lg === true ? 860 : undefined;
  const targetWidth = screens.xxl === true ? 420 : 220;
  const small = { fontSize: token.fontSizeSM } as const;

  const columns: ColumnsType<AuditEvent> = [
    {
      key: "time",
      title: t("audit.columns.time"),
      width: 190,
      render: (_value, event) => (
        <Flex vertical>
          <DateTimeText value={event.occurredAt} />
          <Typography.Text type="secondary" style={small}>
            {formatRelativeTime(event.occurredAt, i18n.language)}
          </Typography.Text>
        </Flex>
      ),
    },
    {
      key: "event",
      title: t("audit.columns.event"),
      render: (_value, event) => (
        <Flex vertical gap={2} align="flex-start" style={{ minWidth: 0 }}>
          <ActionLink
            strong
            style={{ color: token.colorText }}
            onClick={(click) => {
              click.stopPropagation();
              onOpen(event);
            }}
          >
            {text.action(event.action)}
          </ActionLink>
          <GroupTag group={event.group} />
        </Flex>
      ),
    },
    {
      key: "username",
      title: t("audit.columns.username"),
      width: 180,
      render: (_value, event) => (
        <Typography.Text
          ellipsis
          style={{ maxWidth: 200 }}
          {...(event.actorUsername === null && event.actorLabel === null
            ? { type: "secondary" as const }
            : {})}
        >
          <UserText>{text.actor(event)}</UserText>
        </Typography.Text>
      ),
    },
    {
      key: "target",
      title: t("audit.columns.target"),
      responsive: ["md"],
      render: (_value, event) =>
        event.targetLabel === null ? (
          <NoValue />
        ) : (
          <Typography.Text
            ellipsis={{ tooltip: event.targetLabel }}
            style={{ maxWidth: targetWidth }}
          >
            <UserText>{event.targetLabel}</UserText>
          </Typography.Text>
        ),
    },
    {
      key: "result",
      title: t("audit.columns.result"),
      width: 120,
      render: (_value, event) => <ResultTag result={event.result} />,
    },
    {
      key: "ip",
      title: t("audit.columns.ip"),
      width: 150,
      responsive: ["lg"],
      render: (_value, event) =>
        event.clientIp === null ? (
          <NoValue />
        ) : (
          // Wide enough for any IPv4 address; an IPv6 address is cut.
          <Typography.Text
            type="secondary"
            ellipsis={{ tooltip: event.clientIp }}
            style={{ maxWidth: 125 }}
          >
            <bdi dir="ltr">{event.clientIp}</bdi>
          </Typography.Text>
        ),
    },
  ];

  return (
    <TableFrame testId="audit-table-frame">
      <Table<AuditEvent>
        rowKey="id"
        size="middle"
        columns={columns}
        components={{ header: { cell: TableHeaderCell } }}
        dataSource={[...events]}
        loading={loading}
        pagination={false}
        tableLayout="auto"
        {...(scrollWidth === undefined ? {} : { scroll: { x: scrollWidth } })}
        aria-label={t("audit.tableLabel")}
        onRow={(event) => ({
          onClick: () => {
            onOpen(event);
          },
          style: { cursor: "pointer" },
        })}
        locale={{
          emptyText: (
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={t(filtered ? "audit.empty.filtered" : "audit.empty.none")}
            >
              {filtered ? <Button onClick={onClearFilters}>{t("audit.empty.clear")}</Button> : null}
            </Empty>
          ),
        }}
      />
    </TableFrame>
  );
}
