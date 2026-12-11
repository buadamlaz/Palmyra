import {
  IconDots,
  IconDownload,
  IconEye,
  IconFolderPlus,
  IconFolderSymlink,
  IconLayoutGrid,
  IconPencil,
  IconTable,
  IconShare,
  IconTrash,
  IconUpload,
} from "@tabler/icons-react";
import {
  Button,
  Card,
  ConfigProvider,
  Dropdown,
  Empty,
  Flex,
  Input,
  type MenuProps,
  Segmented,
  Select,
  Skeleton,
  Table,
  type TableColumnsType,
  Typography,
  theme,
} from "antd";
import { type DragEvent, type ReactNode, type ThHTMLAttributes, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import type { PageCrumb } from "../../../shared/ui/PageHeader";
import { useCreateFolder, useRename } from "../api/mutations";
import {
  isSortOrder,
  type SortOrder,
  SORT_ORDERS,
  useBrowse,
  useFolder,
  useSearch,
} from "../api/queries";
import { DescriptionCell } from "../components/DescriptionCell";
import { DeleteModal } from "../components/DeleteModal";
import { ItemIcon, startDownload } from "../components/fileKinds";
import { MoveModal } from "../components/MoveModal";
import { NameModal } from "../components/NameModal";
import { PreviewModal } from "../components/PreviewModal";
import { uploads, type UploadTarget } from "../upload/manager";
import { type FileItem, itemKey, type ListItem, type Selection, selectionOf } from "../types";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;
const VIEW_KEY = "files-view-mode";
const SORT_KEY = "files-sort";
// i18next reads ":" as a namespace separator, so the orders map to plain keys.
const SORT_LABELS: Record<SortOrder, string> = {
  "name:asc": "nameAsc",
  "name:desc": "nameDesc",
  "updatedAt:desc": "updatedDesc",
  "updatedAt:asc": "updatedAsc",
  "size:desc": "sizeDesc",
  "size:asc": "sizeAsc",
};
type ViewMode = "table" | "grid";

function readViewMode(): ViewMode {
  try {
    return window.localStorage.getItem(VIEW_KEY) === "grid" ? "grid" : "table";
  } catch {
    return "table";
  }
}

function readSort(): SortOrder {
  try {
    const stored = window.localStorage.getItem(SORT_KEY);
    return isSortOrder(stored) ? stored : "name:asc";
  } catch {
    return "name:asc";
  }
}

function remember(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Private browsing: the choice lasts until reload.
  }
}

type Dialog =
  | { kind: "create" }
  | { kind: "rename"; item: ListItem }
  | { kind: "move"; selection: Selection }
  | { kind: "delete"; selection: Selection }
  | { kind: "preview"; file: FileItem };

export interface FilesPageProps {
  /** The page header, given the page's own actions and the breadcrumb steps after the dashboard. */
  header: (actions: ReactNode, crumbs: readonly PageCrumb[]) => ReactNode;
  /** Opens the share dialog for the given items; absent hides "Share". */
  onShare?: (items: readonly ListItem[]) => void;
}

/** My Files: browse folders, search, and manage files, laid out like Palmr v3. */
export function FilesPage({ header, onShare }: FilesPageProps) {
  const { t, i18n } = useTranslation("files");
  const { token } = theme.useToken();
  const [params, setParams] = useSearchParams();
  const folderId = params.get("folder");
  const query = (params.get("q") ?? "").trim();
  const searching = query.length > 0;
  const [draft, setDraft] = useState(query);
  const [view, setView] = useState<ViewMode>(readViewMode);
  const [sort, setSort] = useState<SortOrder>(readSort);
  const [selected, setSelected] = useState<string[]>([]);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [dragging, setDragging] = useState(false);
  const [seenLocation, setSeenLocation] = useState(`${folderId ?? ""}|${query}`);

  // A new folder or search starts with nothing selected.
  const location = `${folderId ?? ""}|${query}`;
  if (seenLocation !== location) {
    setSeenLocation(location);
    setSelected([]);
    setDraft(query);
  }

  const browse = useBrowse(folderId, sort, !searching);
  const search = useSearch(query, sort, searching);
  const listing = searching ? search : browse;
  const folder = useFolder(searching ? null : folderId);
  const createFolder = useCreateFolder();
  const rename = useRename();

  const items = useMemo(
    () => listing.data?.pages.flatMap((page) => page.items) ?? [],
    [listing.data],
  );
  const selectedItems = items.filter((item) => selected.includes(itemKey(item)));

  const navigate = (next: { folder?: string | null; q?: string | null }) => {
    const nextParams = new URLSearchParams();
    const nextFolder = next.folder === undefined ? folderId : next.folder;
    if (nextFolder !== null && next.q == null) {
      nextParams.set("folder", nextFolder);
    }
    if (next.q != null && next.q.trim().length > 0) {
      nextParams.set("q", next.q.trim());
    }
    setParams(nextParams);
  };

  const open = (item: ListItem) => {
    if (item.kind === "folder") {
      navigate({ folder: item.id, q: null });
    } else {
      setDialog({ kind: "preview", file: item });
    }
  };

  const menuFor = (item: ListItem): MenuProps => ({
    items: [
      ...(item.kind === "file"
        ? [
            { key: "preview", icon: <IconEye {...ICON} />, label: t("actions.preview") },
            { key: "download", icon: <IconDownload {...ICON} />, label: t("actions.download") },
          ]
        : []),
      ...(onShare === undefined
        ? []
        : [{ key: "share", icon: <IconShare {...ICON} />, label: t("actions.share") }]),
      { key: "rename", icon: <IconPencil {...ICON} />, label: t("actions.rename") },
      { key: "move", icon: <IconFolderSymlink {...ICON} />, label: t("actions.move") },
      { type: "divider" as const },
      { key: "delete", icon: <IconTrash {...ICON} />, label: t("actions.delete"), danger: true },
    ],
    onClick: ({ key, domEvent }) => {
      domEvent.stopPropagation();
      if (key === "preview" && item.kind === "file") {
        setDialog({ kind: "preview", file: item });
      } else if (key === "download") {
        startDownload(item.id);
      } else if (key === "share") {
        onShare?.([item]);
      } else if (key === "rename") {
        setDialog({ kind: "rename", item });
      } else if (key === "move") {
        setDialog({ kind: "move", selection: selectionOf([item]) });
      } else if (key === "delete") {
        setDialog({ kind: "delete", selection: selectionOf([item]) });
      }
    },
  });

  const actionsButton = (item: ListItem) => (
    <Dropdown menu={menuFor(item)} trigger={["click"]}>
      <Button
        type="text"
        size="small"
        icon={<IconDots {...ICON} />}
        aria-label={t("actions.more", { name: item.name })}
        onClick={(event) => {
          event.stopPropagation();
        }}
      />
    </Dropdown>
  );

  const sizeOf = (item: ListItem) =>
    formatBytes(item.kind === "folder" ? item.totalBytes : item.sizeBytes, i18n.language);

  const nameCell = (item: ListItem) => (
    <Flex align="center" gap={10} style={{ minWidth: 0 }}>
      <ItemIcon item={item} />
      <Flex vertical style={{ minWidth: 0 }}>
        <Typography.Link
          ellipsis
          onClick={(event) => {
            event.stopPropagation();
            open(item);
          }}
          style={{ color: token.colorText, fontWeight: 500 }}
        >
          {item.name}
        </Typography.Link>
        {item.kind === "file" && item.path !== undefined && searching ? (
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }} ellipsis>
            {[t("breadcrumb.root"), ...item.path.map((step) => step.name)].join(" / ")}
          </Typography.Text>
        ) : null}
      </Flex>
    </Flex>
  );

  const columns: TableColumnsType<ListItem> = [
    { key: "name", title: t("columns.name"), render: (_, item) => nameCell(item) },
    {
      key: "description",
      title: t("columns.description"),
      ellipsis: true,
      render: (_, item) => <DescriptionCell item={item} />,
    },
    { key: "size", title: t("columns.size"), width: 120, render: (_, item) => sizeOf(item) },
    {
      key: "updated",
      title: t("columns.updated"),
      width: 200,
      responsive: ["md"],
      render: (_, item) => formatDateTime(item.updatedAt, i18n.language),
    },
    {
      key: "actions",
      title: <span aria-label={t("columns.actions")} />,
      width: 56,
      align: "end",
      render: (_, item) => actionsButton(item),
    },
  ];

  const rootCrumb: PageCrumb = {
    key: "root",
    label: t("breadcrumb.root"),
    to: "?",
    onOpen: () => {
      navigate({ folder: null, q: null });
    },
  };
  const crumbs: PageCrumb[] = searching
    ? [rootCrumb, { key: "search", label: t("search.results", { query }) }]
    : folderId === null
      ? [{ key: "root", label: t("breadcrumb.root") }]
      : [
          rootCrumb,
          ...(folder.data?.path ?? []).map((step) => ({
            key: step.id,
            label: step.name,
            to: `?folder=${encodeURIComponent(step.id)}`,
            onOpen: () => {
              navigate({ folder: step.id, q: null });
            },
          })),
        ];

  const uploadTarget: UploadTarget = {
    folderId: searching ? null : folderId,
    label:
      searching || folderId === null
        ? t("breadcrumb.root")
        : [t("breadcrumb.root"), ...(folder.data?.path ?? []).map((step) => step.name)].join(" / "),
  };
  const hasFiles = (event: DragEvent) => event.dataTransfer.types.includes("Files");

  const emptyText = searching ? t("empty.search", { query }) : t("empty.folder");

  const body = () => {
    if (listing.isError) {
      return (
        <Flex vertical gap={token.marginSM} align="start">
          <ErrorAlert error={listing.error} />
          <Button size="small" onClick={() => void listing.refetch()}>
            {t("actions.retry")}
          </Button>
        </Flex>
      );
    }
    if (listing.isPending) {
      return <Skeleton active paragraph={{ rows: 6 }} data-testid="files-loading" />;
    }
    if (items.length === 0) {
      return <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={emptyText} />;
    }
    if (view === "grid") {
      return (
        <div
          data-testid="files-grid"
          style={{
            display: "grid",
            gap: token.marginSM,
            gridTemplateColumns: "repeat(auto-fill, minmax(160px, 1fr))",
          }}
        >
          {items.map((item) => (
            <Card
              key={itemKey(item)}
              size="small"
              hoverable
              onClick={() => {
                open(item);
              }}
              styles={{ body: { padding: token.paddingSM } }}
            >
              <Flex justify="space-between" align="start">
                <ItemIcon item={item} size={44} />
                {actionsButton(item)}
              </Flex>
              <Typography.Text strong ellipsis style={{ display: "block", marginTop: 8 }}>
                {item.name}
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {sizeOf(item)}
              </Typography.Text>
            </Card>
          ))}
        </div>
      );
    }
    // Palmr v3's file table: its own rounded frame, a muted header, no rules
    // between rows or columns, and a tinted row under the pointer.
    const headerCell = {
      fontSize: token.fontSizeSM,
      fontWeight: 600,
      color: token.colorTextSecondary,
      borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
    };
    // Every header cell, the selection column's included, gets the same face.
    const HeaderCell = (props: ThHTMLAttributes<HTMLTableCellElement>) => (
      <th {...props} style={{ ...props.style, ...headerCell }} />
    );
    return (
      <div
        data-testid="files-table-frame"
        style={{
          border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
          borderRadius: token.borderRadiusLG,
          boxShadow: token.boxShadowTertiary,
          overflow: "hidden",
        }}
      >
        <ConfigProvider
          theme={{
            components: {
              Table: {
                headerBg: token.colorFillQuaternary,
                headerSplitColor: "transparent",
                borderColor: "transparent",
                rowHoverBg: token.colorFillTertiary,
                headerBorderRadius: 0,
              },
            },
          }}
        >
          <Table<ListItem>
            data-testid="files-table"
            rowKey={itemKey}
            columns={columns}
            components={{ header: { cell: HeaderCell } }}
            dataSource={items}
            pagination={false}
            size="middle"
            rowSelection={{
              selectedRowKeys: selected,
              onChange: (keys) => {
                setSelected(keys.map(String));
              },
            }}
            onRow={(item) => ({
              onDoubleClick: () => {
                open(item);
              },
            })}
          />
        </ConfigProvider>
      </div>
    );
  };

  const nameDialog = () => {
    if (dialog?.kind === "create") {
      return (
        <NameModal
          title={t("create.title")}
          okText={t("create.submit")}
          initialName=""
          onSubmit={(name) =>
            createFolder.mutateAsync({ name, parentId: searching ? null : folderId })
          }
          onClose={() => {
            setDialog(null);
          }}
        />
      );
    }
    if (dialog?.kind === "rename") {
      const { item } = dialog;
      return (
        <NameModal
          title={t("rename.title")}
          okText={t("rename.submit")}
          initialName={item.name}
          onSubmit={(name) => rename.mutateAsync({ item, name })}
          onClose={() => {
            setDialog(null);
          }}
        />
      );
    }
    return null;
  };

  return (
    <>
      {header(
        <Flex gap={token.marginXS} wrap>
          <Button
            icon={<IconFolderPlus {...ICON} />}
            onClick={() => {
              setDialog({ kind: "create" });
            }}
          >
            {t("actions.createFolder")}
          </Button>
          <Button
            type="primary"
            icon={<IconUpload {...ICON} />}
            onClick={() => {
              uploads.openPanel(uploadTarget);
            }}
          >
            {t("actions.upload")}
          </Button>
        </Flex>,
        crumbs,
      )}
      <Card
        data-testid="files-page"
        onDragOver={(event) => {
          if (hasFiles(event)) {
            event.preventDefault();
            setDragging(true);
          }
        }}
        onDragLeave={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
            setDragging(false);
          }
        }}
        onDrop={(event) => {
          if (!hasFiles(event)) {
            return;
          }
          event.preventDefault();
          setDragging(false);
          const files = [...event.dataTransfer.files];
          uploads.openPanel(uploadTarget);
          void uploads.add(files, uploadTarget);
        }}
        style={{
          position: "relative",
          ...(dragging ? { outline: `2px dashed ${token.colorPrimary}`, outlineOffset: -2 } : {}),
        }}
      >
        {dragging ? (
          <Flex
            align="center"
            justify="center"
            style={{
              position: "absolute",
              inset: 0,
              zIndex: 2,
              borderRadius: token.borderRadiusLG,
              background: `color-mix(in srgb, ${token.colorPrimaryBg} 85%, transparent)`,
              pointerEvents: "none",
            }}
          >
            <Typography.Text strong style={{ color: token.colorPrimaryText }}>
              {t("upload.dropPage")}
            </Typography.Text>
          </Flex>
        ) : null}
        <Flex vertical gap={token.marginMD}>
          <Flex justify="space-between" align="center" gap={token.marginSM} wrap>
            <Input.Search
              allowClear
              aria-label={t("search.label")}
              placeholder={t("search.placeholder")}
              value={draft}
              onChange={(event) => {
                setDraft(event.target.value);
                if (event.target.value === "" && searching) {
                  navigate({ q: null });
                }
              }}
              onSearch={(value) => {
                navigate({ q: value.trim().length > 0 ? value : null });
              }}
              style={{ flex: "1 1 220px", maxWidth: 360 }}
            />
            <Flex gap={token.marginXS} align="center">
              <Select<SortOrder>
                aria-label={t("sort.label")}
                value={sort}
                onChange={(value) => {
                  setSort(value);
                  remember(SORT_KEY, value);
                }}
                options={SORT_ORDERS.map((order) => ({
                  value: order,
                  label: t(`sort.${SORT_LABELS[order]}`),
                }))}
                popupMatchSelectWidth={false}
                style={{ minWidth: 190 }}
              />
              <Segmented<ViewMode>
                aria-label={t("view.label")}
                value={view}
                onChange={(value) => {
                  setView(value);
                  remember(VIEW_KEY, value);
                }}
                options={[
                  { value: "table", icon: <IconTable {...ICON} />, title: t("view.table") },
                  { value: "grid", icon: <IconLayoutGrid {...ICON} />, title: t("view.grid") },
                ]}
              />
            </Flex>
          </Flex>
          {folder.isError && !searching ? <ErrorAlert error={folder.error} /> : null}
          {selectedItems.length > 0 ? (
            <Flex
              align="center"
              gap={token.marginSM}
              wrap
              data-testid="files-selection"
              style={{
                paddingBlock: token.paddingXS,
                paddingInline: token.paddingSM,
                background: token.colorPrimaryBg,
                border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorPrimaryBorder}`,
                borderRadius: token.borderRadiusLG,
              }}
            >
              <Typography.Text strong>
                {t("selection.count", { count: selectedItems.length })}
              </Typography.Text>
              <Button
                size="small"
                icon={<IconFolderSymlink {...ICON} />}
                onClick={() => {
                  setDialog({ kind: "move", selection: selectionOf(selectedItems) });
                }}
              >
                {t("actions.move")}
              </Button>
              {onShare === undefined ? null : (
                <Button
                  size="small"
                  icon={<IconShare {...ICON} />}
                  onClick={() => {
                    onShare(selectedItems);
                  }}
                >
                  {t("actions.share")}
                </Button>
              )}
              <Button
                size="small"
                danger
                icon={<IconTrash {...ICON} />}
                onClick={() => {
                  setDialog({ kind: "delete", selection: selectionOf(selectedItems) });
                }}
              >
                {t("actions.delete")}
              </Button>
              <Button
                size="small"
                type="text"
                onClick={() => {
                  setSelected([]);
                }}
              >
                {t("selection.clear")}
              </Button>
            </Flex>
          ) : null}
          {body()}
          {listing.hasNextPage ? (
            <Flex justify="center">
              <Button
                loading={listing.isFetchingNextPage}
                onClick={() => void listing.fetchNextPage()}
              >
                {t("actions.loadMore")}
              </Button>
            </Flex>
          ) : null}
        </Flex>
      </Card>
      {nameDialog()}
      {dialog?.kind === "move" ? (
        <MoveModal
          selection={dialog.selection}
          onClose={() => {
            setDialog(null);
          }}
          onMoved={() => {
            setSelected([]);
          }}
        />
      ) : null}
      {dialog?.kind === "delete" ? (
        <DeleteModal
          selection={dialog.selection}
          onClose={() => {
            setDialog(null);
          }}
          onDeleted={() => {
            setSelected([]);
          }}
        />
      ) : null}
      {dialog?.kind === "preview" ? (
        <PreviewModal
          file={dialog.file}
          onClose={() => {
            setDialog(null);
          }}
        />
      ) : null}
    </>
  );
}
