import {
  IconArrowsMove,
  IconDots,
  IconDownload,
  IconEdit,
  IconExternalLink,
  IconEye,
  IconFolder,
  IconInbox,
  IconPlus,
  IconPlayerPause,
  IconPlayerPlay,
  IconRefresh,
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
  message,
  Segmented,
  Skeleton,
  Table,
  type TableColumnsType,
  theme,
  Tooltip,
  Typography,
} from "antd";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { FormActions } from "../../../shared/ui/FormActions";
import { ErrorAlert } from "../../../shared/errors";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { SearchInput } from "../../../shared/ui/SearchInput";
import { ActionLink } from "../../../shared/ui/ActionLink";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import { LinkMailPanel } from "../../../shared/ui/LinkMailPanel";
import {
  type ReceivedFile,
  type ReverseShare,
  receivedArchiveUrl,
  receivedContentUrl,
  receivePageUrl,
  receiveUrl,
  useMoveAllReceivedFiles,
  useMoveReceivedFile,
  useDeleteReceivedFile,
  useDeleteReverseShare,
  useDeleteReverseShareInvite,
  useInviteToReverseShare,
  useLinkPolicy,
  useReceivedFiles,
  useResendReverseShareInvite,
  useReverseShare,
  useReverseShareInvites,
  useReverseShares,
  useUpdateReverseShare,
} from "../api/api";
import { CopyLinkButton, SecurityTag, StateTag } from "../components/parts";
import { ReverseShareFormModal } from "../components/ReverseShareFormModal";
import { UserText } from "../../../shared/ui/UserText";
import { DialogTitle } from "../../../shared/ui/DialogTitle";
import { ActionsHeader } from "../../../shared/ui/ActionsHeader";
import { DateTimeText } from "../../../shared/ui/DateTimeText";
import { scrollingModalBody } from "../../../shared/ui/modalBody";
import { startDownload } from "../../../shared/api/download";
import { LinkStats, LinkToggleButton } from "../../../shared/ui/LinkDetails";

function isTextField(element: Element | null): boolean {
  return (
    element instanceof HTMLInputElement ||
    element instanceof HTMLTextAreaElement ||
    (element instanceof HTMLElement && element.isContentEditable)
  );
}

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;
type Filter = "all" | "active" | "ended";

export interface ReverseSharesPageProps {
  /** The page header, given the page's own actions. */
  header: (actions: ReactNode) => ReactNode;
}

function counted(count: number, max: number | null): string {
  return max === null ? String(count) : `${String(count)} / ${String(max)}`;
}

/** Receive links: a table of the caller's upload links and a details dialog with what arrived. */
export function ReverseSharesPage({ header }: ReverseSharesPageProps) {
  const { t, i18n } = useTranslation("reverseShares");
  const { token } = theme.useToken();
  const links = useReverseShares();
  const update = useUpdateReverseShare();
  const remove = useDeleteReverseShare();
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const [editId, setEditId] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<ReverseShare | null>(null);

  const all = useMemo(() => links.data?.pages.flatMap((page) => page.items) ?? [], [links.data]);
  const needle = query.trim().toLocaleLowerCase(i18n.language);
  const rows = all.filter((link) => {
    if (filter === "active" && link.state !== "active") {
      return false;
    }
    if (filter === "ended" && link.state === "active") {
      return false;
    }
    return (
      needle === "" ||
      (link.name ?? "").toLocaleLowerCase(i18n.language).includes(needle) ||
      link.alias.includes(needle)
    );
  });
  const activeCount = all.filter((link) => link.state === "active").length;

  const menuFor = (link: ReverseShare): MenuProps => ({
    items: [
      { key: "open", icon: <IconEye {...ICON} />, label: t("actions.open") },
      { key: "page", icon: <IconExternalLink {...ICON} />, label: t("actions.openPage") },
      { key: "edit", icon: <IconEdit {...ICON} />, label: t("actions.edit") },
      link.isActive
        ? { key: "toggle", icon: <IconPlayerPause {...ICON} />, label: t("actions.disable") }
        : { key: "toggle", icon: <IconPlayerPlay {...ICON} />, label: t("actions.enable") },
      { type: "divider" as const },
      { key: "delete", icon: <IconTrash {...ICON} />, label: t("actions.delete"), danger: true },
    ],
    onClick: ({ key, domEvent }) => {
      domEvent.stopPropagation();
      if (key === "open") {
        setOpenId(link.id);
      } else if (key === "page") {
        window.open(receivePageUrl(link.alias), "_blank", "noopener");
      } else if (key === "edit") {
        setEditId(link.id);
      } else if (key === "toggle") {
        update.mutate({ id: link.id, body: { isActive: !link.isActive } });
      } else if (key === "delete") {
        setDeleting(link);
      }
    },
  });

  const columns: TableColumnsType<ReverseShare> = [
    {
      key: "name",
      title: t("columns.name"),
      render: (_, link) => (
        <Flex vertical style={{ minWidth: 0 }}>
          <ActionLink
            strong
            ellipsis
            style={{ color: token.colorText }}
            title={link.name ?? link.alias}
            onClick={(event) => {
              event.stopPropagation();
              setOpenId(link.id);
            }}
          >
            <UserText>{link.name ?? link.alias}</UserText>
          </ActionLink>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            <bdi dir="ltr">{`/r/${link.alias}`}</bdi>
          </Typography.Text>
        </Flex>
      ),
    },
    {
      key: "state",
      title: t("columns.state"),
      width: 150,
      responsive: ["sm"],
      render: (_, link) => <StateTag state={link.state} expiresAt={link.expiresAt} />,
    },
    {
      key: "security",
      title: t("columns.security"),
      width: 130,
      responsive: ["md"],
      render: (_, link) => <SecurityTag password={link.passwordProtected} />,
    },
    {
      key: "files",
      title: t("columns.files"),
      width: 100,
      responsive: ["md"],
      render: (_, link) => counted(link.fileCount, link.maxFiles),
    },
    {
      key: "size",
      title: t("columns.size"),
      width: 150,
      responsive: ["lg"],
      render: (_, link) =>
        link.maxTotalBytes === null
          ? formatBytes(link.totalBytes, i18n.language)
          : `${formatBytes(link.totalBytes, i18n.language)} / ${formatBytes(link.maxTotalBytes, i18n.language)}`,
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("columns.actions")} />,
      width: 96,
      align: "end",
      render: (_, link) => (
        <Flex
          justify="end"
          gap={2}
          onClick={(event) => {
            event.stopPropagation();
          }}
        >
          <CopyLinkButton alias={link.alias} />
          <Dropdown menu={menuFor(link)} trigger={["click"]}>
            <Button
              type="text"
              size="small"
              icon={<IconDots {...ICON} />}
              aria-label={t("actions.more", { name: link.name ?? link.alias })}
            />
          </Dropdown>
        </Flex>
      ),
    },
  ];

  const body = () => {
    if (links.isError) {
      return (
        <Flex vertical gap={token.marginSM}>
          <ErrorAlert error={links.error} />
          <FormActions>
            <Button
              icon={<IconRefresh {...ICON} />}
              size="small"
              onClick={() => void links.refetch()}
            >
              {t("actions.retry")}
            </Button>
          </FormActions>
        </Flex>
      );
    }
    if (links.isPending) {
      return <Skeleton active paragraph={{ rows: 5 }} />;
    }
    if (all.length === 0) {
      return (
        <Empty
          image={
            <IconInbox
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
          <Button
            icon={<IconPlus {...ICON} />}
            type="primary"
            onClick={() => {
              setCreating(true);
            }}
          >
            {t("actions.create")}
          </Button>
        </Empty>
      );
    }
    return (
      <TableFrame>
        <Table<ReverseShare>
          data-testid="receive-table"
          rowKey="id"
          columns={columns}
          components={{ header: { cell: TableHeaderCell } }}
          dataSource={rows}
          pagination={false}
          onRow={(link) => ({
            onClick: () => {
              setOpenId(link.id);
            },
            style: { cursor: "pointer" },
          })}
          locale={{ emptyText: t("empty.filtered") }}
        />
      </TableFrame>
    );
  };

  return (
    <>
      {header(
        <Button
          type="primary"
          icon={<IconPlus {...ICON} />}
          onClick={() => {
            setCreating(true);
          }}
        >
          {t("actions.create")}
        </Button>,
      )}
      <Card data-testid="receive-page">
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
          {links.hasNextPage ? (
            <FormActions>
              <Button loading={links.isFetchingNextPage} onClick={() => void links.fetchNextPage()}>
                {t("actions.loadMore")}
              </Button>
            </FormActions>
          ) : null}
        </Flex>
      </Card>

      {creating ? (
        <ReverseShareFormModal
          mode="create"
          onClose={() => {
            setCreating(false);
          }}
        />
      ) : null}

      <DetailsModal
        id={openId}
        onClose={() => {
          setOpenId(null);
        }}
        onEdit={setEditId}
      />

      {editId !== null ? (
        <EditLoader
          id={editId}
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

function EditLoader({ id, onClose }: { id: string; onClose: () => void }) {
  const link = useReverseShare(id);
  if (link.data === undefined) {
    return null;
  }
  return <ReverseShareFormModal mode="edit" link={link.data} onClose={onClose} />;
}

function DetailsModal({
  id,
  onClose,
  onEdit,
}: {
  id: string | null;
  onClose: () => void;
  onEdit: (id: string) => void;
}) {
  const { t, i18n } = useTranslation("reverseShares");
  const { token } = theme.useToken();
  const link = useReverseShare(id);
  const files = useReceivedFiles(id);
  const update = useUpdateReverseShare();
  const removeFile = useDeleteReceivedFile();
  const move = useMoveReceivedFile();
  const moveAll = useMoveAllReceivedFiles();
  const policy = useLinkPolicy(id !== null);
  const invites = useReverseShareInvites(id);
  const invite = useInviteToReverseShare();
  const resend = useResendReverseShareInvite();
  const removeInvite = useDeleteReverseShareInvite();

  // The dialog is reused for every link: an error belongs to the link it happened on.
  const resetUpdate = update.reset;
  const resetRemoveFile = removeFile.reset;
  const resetMove = move.reset;
  const resetMoveAll = moveAll.reset;
  const resetInvite = invite.reset;
  const resetResend = resend.reset;
  const resetRemoveInvite = removeInvite.reset;
  useEffect(() => {
    resetUpdate();
    resetRemoveFile();
    resetMove();
    resetMoveAll();
    resetInvite();
    resetResend();
    resetRemoveInvite();
  }, [
    id,
    resetUpdate,
    resetRemoveFile,
    resetMove,
    resetMoveAll,
    resetInvite,
    resetResend,
    resetRemoveInvite,
  ]);
  const [toast, holder] = message.useMessage();
  const [removing, setRemoving] = useState<ReceivedFile | null>(null);
  const data = link.data;
  const received = files.data ?? [];
  // Who sent files: each address or name once, every anonymous upload as one sender.
  const uploaders = new Set(received.map((file) => file.uploaderEmail ?? file.uploaderName ?? ""))
    .size;
  const lastUpload = received.reduce<string | null>(
    (latest, file) => (latest === null || file.receivedAt > latest ? file.receivedAt : latest),
    null,
  );

  // Keyboard users land on the link's first action, not on the close (X) button.
  const copyButton = useRef<HTMLButtonElement>(null);
  const loadedId = data?.id;
  useEffect(() => {
    if (id !== null && loadedId === id) {
      copyButton.current?.focus({ preventScroll: true });
    }
  }, [id, loadedId]);

  const fileColumns: TableColumnsType<ReceivedFile> = [
    {
      key: "name",
      title: t("columns.name"),
      render: (_, file) => (
        <Flex align="center" gap={token.marginXS} style={{ minWidth: 0 }}>
          <FileTypeIcon contentType={file.contentType} size={28} />
          <Flex vertical style={{ minWidth: 0 }}>
            <Typography.Text ellipsis>
              <UserText>{file.name}</UserText>
            </Typography.Text>
            {file.directory === "" ? null : (
              <Typography.Text
                type="secondary"
                ellipsis
                data-testid="received-directory"
                style={{ fontSize: token.fontSizeSM }}
              >
                <Flex component="span" align="center" gap={4}>
                  <IconFolder {...ICON} width={14} height={14} />
                  <UserText>{file.directory}</UserText>
                </Flex>
              </Typography.Text>
            )}
            {file.description === null ? null : (
              <Typography.Text type="secondary" ellipsis style={{ fontSize: token.fontSizeSM }}>
                <UserText>{file.description}</UserText>
              </Typography.Text>
            )}
          </Flex>
        </Flex>
      ),
    },
    {
      key: "from",
      title: t("detail.from"),
      width: 170,
      responsive: ["md"],
      render: (_, file) => (
        <Flex vertical style={{ minWidth: 0 }}>
          <Typography.Text ellipsis>
            {file.uploaderName === null ? (
              t("detail.anonymous")
            ) : (
              <UserText>{file.uploaderName}</UserText>
            )}
          </Typography.Text>
          {file.uploaderEmail === null ? null : (
            <Typography.Text type="secondary" ellipsis style={{ fontSize: token.fontSizeSM }}>
              <UserText>{file.uploaderEmail}</UserText>
            </Typography.Text>
          )}
        </Flex>
      ),
    },
    {
      key: "size",
      title: t("columns.size"),
      width: 90,
      align: "end",
      responsive: ["sm"],
      render: (_, file) => formatBytes(file.sizeBytes, i18n.language),
    },
    {
      key: "at",
      title: t("detail.receivedAt"),
      responsive: ["lg"],
      render: (_, file) => <DateTimeText value={file.receivedAt} />,
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("columns.actions")} />,
      width: 132,
      align: "end",
      render: (_, file) => (
        <Flex justify="end" gap={2}>
          <Tooltip title={t("detail.download")}>
            <Button
              type="text"
              size="small"
              icon={<IconDownload {...ICON} />}
              aria-label={t("detail.downloadNamed", { name: file.name })}
              onClick={() => {
                startDownload(receivedContentUrl(file.id));
              }}
            />
          </Tooltip>
          <Tooltip title={t("detail.moveToFiles")}>
            <Button
              type="text"
              size="small"
              icon={<IconArrowsMove {...ICON} />}
              aria-label={t("detail.moveNamed", { name: file.name })}
              loading={move.isPending && move.variables === file.id}
              disabled={moveAll.isPending}
              onClick={() => {
                move.mutate(file.id, {
                  onSuccess: (moved) => {
                    void toast.success(t("detail.moved", { name: moved.name }));
                  },
                });
              }}
            />
          </Tooltip>
          <Tooltip title={t("detail.deleteFile")}>
            <Button
              type="text"
              size="small"
              danger
              icon={<IconTrash {...ICON} />}
              aria-label={t("detail.deleteNamed", { name: file.name })}
              onClick={() => {
                setRemoving(file);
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
          icon={IconInbox}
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
      afterOpenChange={(open) => {
        // The open animation can end after someone has started typing in a
        // field of the dialog: never pull focus out of it.
        if (open && !isTextField(document.activeElement)) {
          copyButton.current?.focus({ preventScroll: true });
        }
      }}
      destroyOnHidden
    >
      {holder}
      {data === undefined ? (
        link.isError ? (
          <ErrorAlert error={link.error} />
        ) : (
          <Skeleton active />
        )
      ) : (
        <Flex vertical gap={token.marginLG} data-testid="receive-details">
          <Flex vertical gap={token.marginXS}>
            <Typography.Text copyable={{ text: receiveUrl(data.alias) }} type="secondary">
              <bdi dir="ltr">{receiveUrl(data.alias).replace(/^https?:\/\//, "")}</bdi>
            </Typography.Text>
            <Flex gap={token.marginXS} wrap>
              <StateTag state={data.state} expiresAt={data.expiresAt} layout="inline" />
              <SecurityTag password={data.passwordProtected} />
            </Flex>
          </Flex>
          <FormActions>
            <CopyLinkButton ref={copyButton} alias={data.alias} label />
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
                {
                  key: "files",
                  label: t("columns.files"),
                  value: data.fileCount,
                  limit: data.maxFiles === null ? null : String(data.maxFiles),
                },
                {
                  key: "size",
                  label: t("detail.totalSize"),
                  value: formatBytes(data.totalBytes, i18n.language),
                  limit:
                    data.maxTotalBytes === null
                      ? null
                      : formatBytes(data.maxTotalBytes, i18n.language),
                },
                { key: "uploaders", label: t("detail.uploaders"), value: uploaders },
              ]}
              meta={[
                `${t("detail.created")}: ${formatDateTime(data.createdAt, i18n.language)}`,
                `${t("detail.lastUpload")}: ${
                  lastUpload === null
                    ? t("detail.never")
                    : formatDateTime(lastUpload, i18n.language)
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
                {`${t("detail.files")} · ${String(received.length)}`}
              </Typography.Title>
              <Flex gap={token.marginXS} wrap>
                <Button
                  icon={<IconArrowsMove {...ICON} />}
                  disabled={received.length === 0 || move.isPending}
                  loading={moveAll.isPending}
                  onClick={() => {
                    moveAll.mutate(data.id, {
                      onSuccess: () => {
                        void toast.success(t("detail.movedAll"));
                      },
                    });
                  }}
                >
                  {t("detail.moveAll")}
                </Button>
                <Button
                  icon={<IconDownload {...ICON} />}
                  disabled={received.length === 0}
                  onClick={() => {
                    startDownload(receivedArchiveUrl(data.id));
                  }}
                >
                  {t("detail.downloadAll")}
                </Button>
              </Flex>
            </Flex>
            {files.isError ? <ErrorAlert error={files.error} /> : null}
            {move.isError ? <ErrorAlert error={move.error} /> : null}
            {moveAll.isError ? <ErrorAlert error={moveAll.error} /> : null}
            <TableFrame>
              <Table<ReceivedFile>
                data-testid="received-table"
                rowKey="id"
                size="small"
                columns={fileColumns}
                components={{ header: { cell: TableHeaderCell } }}
                dataSource={received}
                loading={files.isPending}
                pagination={received.length > 20 ? { pageSize: 20, size: "small" } : false}
                locale={{ emptyText: t("detail.noFiles") }}
              />
            </TableFrame>
          </Flex>
          <LinkMailPanel
            title={t("common:linkMail.titleInvite")}
            rows={(invites.data ?? []).map((row) => ({
              id: row.id,
              email: row.email,
              lastSentAt: row.lastSentAt,
              count: row.sendCount,
              state: row.lastSendState,
            }))}
            smtp={policy.data?.smtpConfigured ?? false}
            enabled={policy.data?.linkMailEnabled ?? true}
            passwordProtected={data.passwordProtected}
            adding={invite.isPending}
            resendingId={resend.isPending ? resend.variables.inviteId : null}
            rowError={
              resend.isError ? { id: resend.variables.inviteId, error: resend.error } : null
            }
            error={invites.error ?? invite.error ?? removeInvite.error}
            onAdd={(emails) => invite.mutateAsync({ id: data.id, emails })}
            onResend={(inviteId) => {
              resend.mutate({ id: data.id, inviteId });
            }}
            onRemove={(inviteId) => {
              removeInvite.mutate({ id: data.id, inviteId });
            }}
          />
        </Flex>
      )}
      <Modal
        open={removing !== null}
        title={<DialogTitle icon={IconTrash}>{t("detail.deleteFileTitle")}</DialogTitle>}
        okText={t("delete.confirm")}
        okButtonProps={{ danger: true, loading: removeFile.isPending }}
        cancelText={t("form.cancel")}
        onCancel={() => {
          setRemoving(null);
        }}
        onOk={() => {
          if (removing !== null) {
            removeFile.mutate(removing.id, {
              onSuccess: () => {
                setRemoving(null);
              },
            });
          }
        }}
      >
        <Typography.Paragraph>
          {t("detail.deleteFileText", { name: removing?.name ?? "" })}
        </Typography.Paragraph>
        {removeFile.isError ? <ErrorAlert error={removeFile.error} /> : null}
      </Modal>
    </Modal>
  );
}
