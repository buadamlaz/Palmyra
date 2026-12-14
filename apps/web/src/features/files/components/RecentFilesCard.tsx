import { IconCloudUpload, IconFolders } from "@tabler/icons-react";
import {
  Button,
  Empty,
  Flex,
  Grid,
  Skeleton,
  Table,
  type TableColumnsType,
  theme,
  Typography,
} from "antd";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "react-router";
import type { components } from "../../../shared/api/schema";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import { PATHS } from "../../../shared/paths";
import { DashboardCard } from "../../../shared/ui/DashboardCard";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { useRecentFiles } from "../api/queries";
import { useJoinedPath, UserText } from "../../../shared/ui/UserText";
import { NoValue } from "../../../shared/ui/NoValue";

type RecentFile = components["schemas"]["RecentFile"];

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;
const LIMIT = 5;

function folderLink(file: RecentFile): string {
  return file.folderId === null
    ? PATHS.files
    : `${PATHS.files}?folder=${encodeURIComponent(file.folderId)}`;
}

/** The overview's "recent uploads": the newest files anywhere in My Files. */
export function RecentFilesCard() {
  const { t, i18n } = useTranslation("files");
  const joinPath = useJoinedPath();
  const { token } = theme.useToken();
  const navigate = useNavigate();
  const recent = useRecentFiles(LIMIT);
  // A phone keeps the name only; size and date move under it.
  const phone = Grid.useBreakpoint().sm !== true;

  const columns: TableColumnsType<RecentFile> = [
    {
      key: "name",
      title: t("recent.columns.name"),
      render: (_, file) => (
        <Flex align="center" gap={token.marginSM} style={{ minWidth: 0 }}>
          <FileTypeIcon contentType={file.contentType} size={32} />
          <Flex vertical style={{ minWidth: 0 }}>
            {/* A real link: reachable with Tab, opens with Enter, middle-click works. */}
            <Link to={folderLink(file)} title={file.name} style={{ minWidth: 0 }}>
              <Typography.Text strong ellipsis style={{ color: "inherit" }}>
                <UserText>{file.name}</UserText>
              </Typography.Text>
            </Link>
            <Typography.Text type="secondary" ellipsis style={{ fontSize: token.fontSizeSM }}>
              {phone
                ? `${formatBytes(file.sizeBytes, i18n.language)} · ${formatDateTime(file.createdAt, i18n.language)}`
                : file.path.length === 0
                  ? t("recent.root")
                  : joinPath(file.path.map((step) => step.name))}
            </Typography.Text>
          </Flex>
        </Flex>
      ),
    },
    {
      key: "description",
      title: t("recent.columns.description"),
      responsive: ["lg"],
      render: (_, file) =>
        file.description === null ? (
          <NoValue />
        ) : (
          <Typography.Text type="secondary" ellipsis>
            <UserText>{file.description}</UserText>
          </Typography.Text>
        ),
    },
    {
      key: "size",
      title: t("recent.columns.size"),
      width: 110,
      responsive: ["md"],
      render: (_, file) => (
        <Typography.Text type="secondary">
          {formatBytes(file.sizeBytes, i18n.language)}
        </Typography.Text>
      ),
    },
    {
      key: "added",
      title: t("recent.columns.added"),
      width: 190,
      responsive: ["sm"],
      render: (_, file) => (
        <Typography.Text type="secondary">
          {formatDateTime(file.createdAt, i18n.language)}
        </Typography.Text>
      ),
    },
  ];

  const body = () => {
    if (recent.isError) {
      return (
        <ErrorAlert
          error={recent.error}
          onRetry={() => {
            void recent.refetch();
          }}
        />
      );
    }
    if (recent.data === undefined) {
      return <Skeleton active paragraph={{ rows: 3 }} />;
    }
    if (recent.data.length === 0) {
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
            type="primary"
            icon={<IconCloudUpload {...ICON} width={16} height={16} />}
            onClick={() => {
              void navigate(PATHS.files);
            }}
          >
            {t("recent.upload")}
          </Button>
        </Empty>
      );
    }
    return (
      <TableFrame>
        <Table<RecentFile>
          data-testid="recent-files-table"
          rowKey="id"
          tableLayout="fixed"
          size="middle"
          columns={columns}
          components={{ header: { cell: TableHeaderCell } }}
          dataSource={recent.data}
          pagination={false}
          onRow={(file) => ({
            onClick: () => {
              void navigate(folderLink(file));
            },
            style: { cursor: "pointer" },
          })}
        />
      </TableFrame>
    );
  };

  return (
    <DashboardCard
      testId="recent-files"
      icon={<IconFolders {...ICON} />}
      title={t("recent.title")}
      allLabel={t("recent.all")}
      allTo={PATHS.files}
    >
      {body()}
    </DashboardCard>
  );
}
