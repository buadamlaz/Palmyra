import {
  IconDots,
  IconDownload,
  IconEdit,
  IconEye,
  IconMinus,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlus,
  IconRefresh,
  IconShare,
  IconTrash,
} from "@tabler/icons-react";
import {
  Button,
  Card,
  Dropdown,
  Empty,
  Flex,
  type MenuProps,
  Modal,
  Segmented,
  Skeleton,
  Table,
  type TableColumnsType,
  theme,
  Tooltip,
  Typography,
} from "antd";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { FormActions } from "../../../shared/ui/FormActions";
import { ErrorAlert } from "../../../shared/errors";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { SearchInput } from "../../../shared/ui/SearchInput";
import { ActionLink } from "../../../shared/ui/ActionLink";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import {
  type ShareItem,
  type ShareSummary,
  shareItemsDownloadUrl,
  shareUrl,
  useAddShareRecipients,
  useDeleteShare,
  useLinkPolicy,
  useNotifyShareRecipient,
  useRemoveShareItem,
  useRemoveShareRecipient,
  useShare,
  useShares,
  useUpdateShare,
} from "../api/api";
import {
  CopyLinkButton,
  ExpiryDeleteTag,
  NotifyTag,
  SecurityTag,
  StateTag,
} from "../components/parts";
import { ShareFormModal } from "../components/ShareFormModal";
import { LinkMailPanel } from "../../../shared/ui/LinkMailPanel";
import { UserText } from "../../../shared/ui/UserText";
import { DialogTitle } from "../../../shared/ui/DialogTitle";
import { ActionsHeader } from "../../../shared/ui/ActionsHeader";
import { scrollingModalBody } from "../../../shared/ui/modalBody";
import { startDownload } from "../../../shared/api/download";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import { DateTimeText } from "../../../shared/ui/DateTimeText";
import { LinkStats, LinkToggleButton } from "../../../shared/ui/LinkDetails";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;
type Filter = "all" | "active" | "ended";

export interface SharesPageProps {
  /** The page header, given the page's own actions. */
  header: (actions: ReactNode) => ReactNode;
  /** Where "Create share" leads: shares start from My Files. */
  onCreate: () => void;
}

function limit(count: number, max: number | null): string {
  return max === null ? String(count) : `${String(count)} / ${String(max)}`;
}

/** My Shares, laid out like the design package: a table and a detail drawer. */
export function SharesPage({ header, onCreate }: SharesPageProps) {
  const { t, i18n } = useTranslation("shares");
  const { token } = theme.useToken();
  const shares = useShares();
  const update = useUpdateShare();
  const remove = useDeleteShare();
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [params, setParams] = useSearchParams();
  const [openId, setOpenId] = useState<string | null>(() => params.get("open"));
  const [editId, setEditId] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<ShareSummary | null>(null);

  const all = useMemo(() => shares.data?.pages.flatMap((page) => page.items) ?? [], [shares.data]);
  const needle = query.trim().toLocaleLowerCase(i18n.language);
  const rows = all.filter((share) => {
    if (filter === "active" && share.state !== "active") {
      return false;
    }
    if (filter === "ended" && share.state === "active") {
      return false;
    }
    return (
      needle === "" ||
      (share.name ?? "").toLocaleLowerCase(i18n.language).includes(needle) ||
      share.alias.includes(needle)
    );
  });
  const activeCount = all.filter((share) => share.state === "active").length;

  const toggle = (share: ShareSummary) => {
    update.mutate({ id: share.id, body: { isActive: !share.isActive } });
  };

  const menuFor = (share: ShareSummary): MenuProps => ({
    items: [
      { key: "open", icon: <IconEye {...ICON} />, label: t("actions.open") },
      { key: "edit", icon: <IconEdit {...ICON} />, label: t("actions.edit") },
      share.isActive
        ? { key: "toggle", icon: <IconPlayerPause {...ICON} />, label: t("actions.disable") }
        : { key: "toggle", icon: <IconPlayerPlay {...ICON} />, label: t("actions.enable") },
      { type: "divider" as const },
      { key: "delete", icon: <IconTrash {...ICON} />, label: t("actions.delete"), danger: true },
    ],
    onClick: ({ key, domEvent }) => {
      domEvent.stopPropagation();
      if (key === "open") {
        setOpenId(share.id);
      } else if (key === "edit") {
        setEditId(share.id);
      } else if (key === "toggle") {
        toggle(share);
      } else if (key === "delete") {
        setDeleting(share);
      }
    },
  });

  const columns: TableColumnsType<ShareSummary> = [
    {
      key: "name",
      title: t("columns.name"),
      render: (_, share) => (
        <Flex vertical style={{ minWidth: 0 }}>
          <ActionLink
            strong
            ellipsis
            style={{ color: token.colorText }}
            title={share.name ?? share.alias}
            onClick={(event) => {
              event.stopPropagation();
              setOpenId(share.id);
            }}
          >
            <UserText>{share.name ?? share.alias}</UserText>
          </ActionLink>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            <bdi dir="ltr">{`/s/${share.alias}`}</bdi>
          </Typography.Text>
        </Flex>
      ),
    },
    {
      key: "state",
      title: t("columns.state"),
      width: 150,
      responsive: ["sm"],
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
      key: "views",
      title: t("columns.views"),
      width: 110,
      responsive: ["lg"],
      render: (_, share) => limit(share.viewCount, share.maxViews),
    },
    {
      key: "downloads",
      title: t("columns.downloads"),
      width: 110,
      responsive: ["md"],
      render: (_, share) => limit(share.downloadCount, share.maxDownloads),
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("columns.actions")} />,
      width: 96,
      align: "end",
      render: (_, share) => (
        <Flex
          justify="end"
          gap={2}
          onClick={(event) => {
            event.stopPropagation();
          }}
        >
          <CopyLinkButton alias={share.alias} />
          <Dropdown menu={menuFor(share)} trigger={["click"]}>
            <Button
              type="text"
              size="small"
              icon={<IconDots {...ICON} />}
              aria-label={t("actions.more", { name: share.name ?? share.alias })}
            />
          </Dropdown>
        </Flex>
      ),
    },
  ];

  const body = () => {
    if (shares.isError) {
      return (
        <Flex vertical gap={token.marginSM}>
          <ErrorAlert error={shares.error} />
          <FormActions>
            <Button
              icon={<IconRefresh {...ICON} />}
              size="small"
              onClick={() => void shares.refetch()}
            >
              {t("actions.retry")}
            </Button>
          </FormActions>
        </Flex>
      );
    }
    if (shares.isPending) {
      return <Skeleton active paragraph={{ rows: 5 }} />;
    }
    if (all.length === 0) {
      return (
        <Empty
          image={
            <IconShare
              aria-hidden="true"
              width={48}
              height={48}
              color={token.colorTextQuaternary}
            />
          }
          description={
            <Flex vertical gap={token.marginXXS}>
              <Typography.Text strong>{t("empty.title")}</Typography.Text>
              <Typography.Text type="secondary">{t("empty.text")}</Typography.Text>
            </Flex>
          }
        >
          <Button icon={<IconPlus {...ICON} />} type="primary" onClick={onCreate}>
            {t("actions.create")}
          </Button>
        </Empty>
      );
    }
    return (
      <TableFrame>
        <Table<ShareSummary>
          data-testid="shares-table"
          rowKey="id"
          columns={columns}
          components={{ header: { cell: TableHeaderCell } }}
          dataSource={rows}
          pagination={false}
          onRow={(share) => ({
            onClick: () => {
              setOpenId(share.id);
            },
            style: { cursor: "pointer" },
          })}
          locale={{ emptyText: t("empty.filtered") }}
        />
      </TableFrame>
    );
  };

  const editing = all.find((share) => share.id === editId) ?? null;

  return (
    <>
      {header(
        <Button type="primary" icon={<IconPlus {...ICON} />} onClick={onCreate}>
          {t("actions.create")}
        </Button>,
      )}
      <Card data-testid="shares-page">
        <Flex vertical gap={token.marginMD}>
          <Flex justify="space-between" align="center" gap={token.marginSM} wrap>
            <SearchInput
              allowClear
              aria-label={t("search.label")}
              placeholder={t("search.placeholder")}
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
              // design-ok: the toolbar search field, not a card action row
              style={{ flex: "1 1 220px", maxWidth: 360 }}
            />
            <Segmented<Filter>
              aria-label={t("filter.label")}
              value={filter}
              onChange={setFilter}
              options={[
                { value: "all", label: `${t("filter.all")} · ${String(all.length)}` },
                { value: "active", label: `${t("filter.active")} · ${String(activeCount)}` },
                {
                  value: "ended",
                  label: `${t("filter.ended")} · ${String(all.length - activeCount)}`,
                },
              ]}
            />
          </Flex>
          {update.isError ? <ErrorAlert error={update.error} /> : null}
          {body()}
          {shares.hasNextPage ? (
            <FormActions>
              <Button
                loading={shares.isFetchingNextPage}
                onClick={() => void shares.fetchNextPage()}
              >
                {t("actions.loadMore")}
              </Button>
            </FormActions>
          ) : null}
        </Flex>
      </Card>

      <ShareDetailsModal
        id={openId}
        onClose={() => {
          setOpenId(null);
          if (params.has("open")) {
            setParams({}, { replace: true });
          }
        }}
        onEdit={(id) => {
          setEditId(id);
        }}
      />

      {editId !== null ? (
        <EditLoader
          id={editId}
          fallbackName={editing?.name ?? null}
          onClose={() => {
            setEditId(null);
          }}
        />
      ) : null}

      <Modal
        open={deleting !== null}
        title={<DialogTitle icon={IconTrash}>{t("delete.title")}</DialogTitle>}
        okText={t("delete.confirm")}
        okButtonProps={{ danger: true, loading: remove.isPending }}
        cancelText={t("form.cancel")}
        onCancel={() => {
          setDeleting(null);
        }}
        onOk={() => {
          if (deleting !== null) {
            remove.mutate(deleting.id, {
              onSuccess: () => {
                if (openId === deleting.id) {
                  setOpenId(null);
                }
                setDeleting(null);
              },
            });
          }
        }}
      >
        <Typography.Paragraph>{t("delete.text")}</Typography.Paragraph>
        {remove.isError ? <ErrorAlert error={remove.error} /> : null}
      </Modal>
    </>
  );
}

function EditLoader({
  id,
  onClose,
}: {
  id: string;
  fallbackName: string | null;
  onClose: () => void;
}) {
  const share = useShare(id);
  if (share.data === undefined) {
    return null;
  }
  return <ShareFormModal mode="edit" share={share.data} onClose={onClose} />;
}

function ShareDetailsModal({
  id,
  onClose,
  onEdit,
}: {
  id: string | null;
  onClose: () => void;
  onEdit: (id: string) => void;
}) {
  const { t, i18n } = useTranslation("shares");
  const { token } = theme.useToken();
  const share = useShare(id);
  const update = useUpdateShare();
  const removeItem = useRemoveShareItem();
  const policy = useLinkPolicy(id !== null);
  const addRecipients = useAddShareRecipients();
  const notify = useNotifyShareRecipient();
  const removeRecipient = useRemoveShareRecipient();
  const data = share.data;

  // The dialog is reused for every share: an error belongs to the share it happened on.
  const resetUpdate = update.reset;
  const resetRemoveItem = removeItem.reset;
  const resetAddRecipients = addRecipients.reset;
  const resetNotify = notify.reset;
  const resetRemoveRecipient = removeRecipient.reset;
  useEffect(() => {
    resetUpdate();
    resetRemoveItem();
    resetAddRecipients();
    resetNotify();
    resetRemoveRecipient();
  }, [id, resetUpdate, resetRemoveItem, resetAddRecipients, resetNotify, resetRemoveRecipient]);

  const items = data?.items ?? [];
  const fileCount = items.reduce((sum, item) => sum + (item.fileCount ?? 1), 0);
  const totalBytes = items.reduce((sum, item) => sum + item.sizeBytes, 0);

  const itemColumns: TableColumnsType<ShareItem> = [
    {
      key: "name",
      title: t("columns.name"),
      render: (_, item) => (
        <Flex align="center" gap={token.marginXS} style={{ minWidth: 0 }}>
          <FileTypeIcon
            contentType={item.kind === "folder" ? null : (item.contentType ?? "")}
            size={28}
          />
          <Flex vertical style={{ minWidth: 0 }}>
            <Typography.Text ellipsis>
              <UserText>{item.name}</UserText>
            </Typography.Text>
            {item.fileCount === null ? null : (
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {t("detail.folderFiles", { count: item.fileCount })}
              </Typography.Text>
            )}
          </Flex>
        </Flex>
      ),
    },
    {
      key: "size",
      title: t("columns.size"),
      width: 100,
      align: "end",
      responsive: ["sm"],
      render: (_, item) => formatBytes(item.sizeBytes, i18n.language),
    },
    {
      key: "at",
      title: t("detail.addedAt"),
      responsive: ["md"],
      render: (_, item) => <DateTimeText value={item.addedAt} />,
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("columns.actions")} />,
      width: 96,
      align: "end",
      render: (_, item) => (
        <Flex justify="end" gap={2}>
          <Tooltip title={t("detail.download")}>
            <Button
              type="text"
              size="small"
              icon={<IconDownload {...ICON} />}
              aria-label={t("detail.downloadNamed", { name: item.name })}
              onClick={() => {
                startDownload(shareItemsDownloadUrl([item]));
              }}
            />
          </Tooltip>
          <Tooltip title={t("detail.removeShort")}>
            <Button
              type="text"
              size="small"
              icon={<IconMinus {...ICON} />}
              aria-label={t("detail.remove", { name: item.name })}
              disabled={items.length === 1}
              onClick={() => {
                if (data !== undefined) {
                  removeItem.mutate({ id: data.id, itemId: item.id });
                }
              }}
            />
          </Tooltip>
        </Flex>
      ),
    },
  ];

  return (
    <Modal
      open={id !== null}
      onCancel={onClose}
      width={880}
      centered
      styles={{ body: scrollingModalBody(220) }}
      title={
        <DialogTitle
          icon={IconShare}
          subtitle={<UserText>{data?.name ?? data?.alias ?? ""}</UserText>}
        >
          {t("detail.title")}
        </DialogTitle>
      }
      footer={
        <Button type="primary" onClick={onClose}>
          {t("created.close")}
        </Button>
      }
      destroyOnHidden
    >
      {data === undefined ? (
        share.isError ? (
          <ErrorAlert error={share.error} />
        ) : (
          <Skeleton active />
        )
      ) : (
        <Flex vertical gap={token.marginLG} data-testid="share-details">
          <Flex vertical gap={token.marginXS}>
            <Typography.Text copyable={{ text: shareUrl(data.alias) }} type="secondary">
              <bdi dir="ltr">{shareUrl(data.alias).replace(/^https?:\/\//, "")}</bdi>
            </Typography.Text>
            <Flex gap={token.marginXS} wrap>
              <StateTag state={data.state} expiresAt={data.expiresAt} layout="inline" />
              <SecurityTag password={data.passwordProtected} />
              {data.deleteFilesOnExpiry && data.expiresAt !== null && data.state !== "expired" ? (
                <ExpiryDeleteTag expiresAt={data.expiresAt} />
              ) : null}
              {data.notifyOnDownload ? <NotifyTag /> : null}
            </Flex>
          </Flex>
          <FormActions>
            <CopyLinkButton alias={data.alias} label />
            <Button
              icon={<IconEdit {...ICON} />}
              onClick={() => {
                onEdit(data.id);
              }}
            >
              {t("actions.edit")}
            </Button>
            <LinkToggleButton
              active={data.isActive}
              loading={update.isPending}
              pauseLabel={t("actions.disable")}
              resumeLabel={t("actions.enable")}
              onToggle={() => {
                update.mutate({ id: data.id, body: { isActive: !data.isActive } });
              }}
            />
          </FormActions>
          {update.isError ? <ErrorAlert error={update.error} /> : null}
          <Flex vertical gap={token.marginXS}>
            <LinkStats
              stats={[
                { key: "files", label: t("columns.files"), value: fileCount },
                {
                  key: "size",
                  label: t("detail.totalSize"),
                  value: formatBytes(totalBytes, i18n.language),
                },
                {
                  key: "views",
                  label: t("columns.views"),
                  value: data.viewCount,
                  limit: data.maxViews === null ? null : String(data.maxViews),
                },
                {
                  key: "downloads",
                  label: t("columns.downloads"),
                  value: data.downloadCount,
                  limit: data.maxDownloads === null ? null : String(data.maxDownloads),
                },
              ]}
              meta={[
                `${t("detail.created")}: ${formatDateTime(data.createdAt, i18n.language)}`,
                `${t("detail.lastAccess")}: ${
                  data.lastAccessedAt === null
                    ? t("detail.never")
                    : formatDateTime(data.lastAccessedAt, i18n.language)
                }`,
              ]}
            />
            {data.description === null ? null : (
              <Typography.Paragraph style={{ marginTop: token.marginXS, marginBottom: 0 }}>
                <UserText>{data.description}</UserText>
              </Typography.Paragraph>
            )}
          </Flex>
          <Flex vertical gap={token.marginXS}>
            <Flex justify="space-between" align="center" gap={token.marginSM} wrap>
              <Typography.Title level={5} style={{ margin: 0 }}>
                {`${t("detail.items")} · ${String(items.length)}`}
              </Typography.Title>
              <Button
                icon={<IconDownload {...ICON} />}
                disabled={items.length === 0}
                onClick={() => {
                  startDownload(shareItemsDownloadUrl(items));
                }}
              >
                {t("detail.downloadAll")}
              </Button>
            </Flex>
            {removeItem.isError ? <ErrorAlert error={removeItem.error} /> : null}
            <TableFrame>
              <Table<ShareItem>
                data-testid="share-items"
                rowKey="id"
                size="small"
                columns={itemColumns}
                components={{ header: { cell: TableHeaderCell } }}
                dataSource={items}
                pagination={items.length > 20 ? { pageSize: 20, size: "small" } : false}
              />
            </TableFrame>
          </Flex>
          <LinkMailPanel
            title={t("common:linkMail.titleShare")}
            rows={data.recipients.map((row) => ({
              id: row.id,
              email: row.email,
              lastSentAt: row.lastNotifiedAt,
              count: row.notifyCount,
              state: row.lastNotifyState,
            }))}
            smtp={policy.data?.smtpConfigured ?? false}
            enabled={policy.data?.linkMailEnabled ?? true}
            passwordProtected={data.passwordProtected}
            adding={addRecipients.isPending}
            resendingId={notify.isPending ? notify.variables.recipientId : null}
            rowError={
              notify.isError ? { id: notify.variables.recipientId, error: notify.error } : null
            }
            error={addRecipients.error ?? removeRecipient.error}
            onAdd={(emails) => addRecipients.mutateAsync({ id: data.id, emails })}
            onResend={(recipientId) => {
              notify.mutate({ id: data.id, recipientId });
            }}
            onRemove={(recipientId) => {
              removeRecipient.mutate({ id: data.id, recipientId });
            }}
          />
        </Flex>
      )}
    </Modal>
  );
}
