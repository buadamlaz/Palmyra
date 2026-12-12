import { IconShare } from "@tabler/icons-react";
import {
  Button,
  Empty,
  Flex,
  Skeleton,
  Table,
  type TableColumnsType,
  theme,
  Typography,
} from "antd";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { ErrorAlert } from "../../../shared/errors";
import { formatDateTime } from "../../../shared/format/dateTime";
import { DashboardCard } from "../../../shared/ui/DashboardCard";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { type ShareSummary, useRecentShares } from "../api/api";
import { SecurityTag, StateTag } from "./parts";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;
const LIMIT = 5;

/** The overview's "recent shares", with the same tags as the shares page. */
export function RecentSharesCard() {
  const { t, i18n } = useTranslation("shares");
  const { token } = theme.useToken();
  const navigate = useNavigate();
  const recent = useRecentShares(LIMIT);
  const open = (share: ShareSummary) => {
    void navigate(`/shares?open=${encodeURIComponent(share.id)}`);
  };

  const columns: TableColumnsType<ShareSummary> = [
    {
      key: "name",
      title: t("columns.name"),
      render: (_, share) => (
        <Flex vertical style={{ minWidth: 0 }}>
          <Typography.Text strong ellipsis>
            {share.name ?? share.alias}
          </Typography.Text>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {`/s/${share.alias}`}
          </Typography.Text>
        </Flex>
      ),
    },
    {
      key: "state",
      title: t("columns.state"),
      width: 150,
      render: (_, share) => <StateTag state={share.state} expiresAt={share.expiresAt} />,
    },
    {
      key: "security",
      title: t("columns.security"),
      width: 150,
      responsive: ["md"],
      render: (_, share) => <SecurityTag password={share.passwordProtected} />,
    },
    {
      key: "files",
      title: t("columns.files"),
      width: 80,
      responsive: ["lg"],
      render: (_, share) => share.itemCount,
    },
    {
      key: "created",
      title: t("recent.created"),
      width: 190,
      responsive: ["lg"],
      render: (_, share) => (
        <Typography.Text type="secondary">
          {formatDateTime(share.createdAt, i18n.language)}
        </Typography.Text>
      ),
    },
  ];

  const body = () => {
    if (recent.isError) {
      return <ErrorAlert error={recent.error} />;
    }
    if (recent.data === undefined) {
      return <Skeleton active paragraph={{ rows: 3 }} />;
    }
    if (recent.data.items.length === 0) {
      return (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={
            <Flex vertical gap={token.marginXXS}>
              <Typography.Text strong>{t("recent.emptyTitle")}</Typography.Text>
              <Typography.Text type="secondary">{t("recent.emptyText")}</Typography.Text>
            </Flex>
          }
        >
          <Button
            onClick={() => {
              void navigate("/files");
            }}
          >
            {t("recent.toFiles")}
          </Button>
        </Empty>
      );
    }
    return (
      <TableFrame>
        <Table<ShareSummary>
          data-testid="recent-shares-table"
          rowKey="id"
          size="middle"
          columns={columns}
          components={{ header: { cell: TableHeaderCell } }}
          dataSource={recent.data.items}
          pagination={false}
          onRow={(share) => ({
            onClick: () => {
              open(share);
            },
            style: { cursor: "pointer" },
          })}
        />
      </TableFrame>
    );
  };

  return (
    <DashboardCard
      testId="recent-shares"
      icon={<IconShare {...ICON} />}
      title={t("recent.title")}
      allLabel={t("recent.all")}
      allTo="/shares"
    >
      {body()}
    </DashboardCard>
  );
}
