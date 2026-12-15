import {
  IconArrowsMove,
  IconCloudUpload,
  IconDots,
  IconDownload,
  IconEdit,
  IconFolderPlus,
  IconRefresh,
  IconShare,
  IconTrash,
} from "@tabler/icons-react";
import {
  Alert,
  Button,
  Card,
  Dropdown,
  Empty,
  Flex,
  Grid,
  type MenuProps,
  message,
  Select,
  Skeleton,
  Table,
  type TableColumnsType,
  Typography,
  theme,
} from "antd";
import { type DragEvent, type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { FormActions } from "../../../shared/ui/FormActions";
import { ErrorAlert, presentError } from "../../../shared/errors";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { SearchInput } from "../../../shared/ui/SearchInput";
import { ActionLink } from "../../../shared/ui/ActionLink";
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
import { InlineEdit } from "../components/InlineEdit";
import { DeleteModal } from "../components/DeleteModal";
import { downloadSelection, ItemIcon, startDownload } from "../components/fileKinds";
import { MoveModal } from "../components/MoveModal";
import { NameModal } from "../components/NameModal";
import { SelectionBar } from "../components/SelectionBar";
import { uploads, type UploadTarget } from "../upload/manager";
import { itemKey, type ListItem, type Selection, selectionOf } from "../types";
import { GridTile } from "../../../shared/ui/GridTile";
import { OpenFolderIcon } from "../../../shared/ui/OpenFolderIcon";
import { type ViewMode, ViewToggle } from "../../../shared/ui/ViewToggle";
import { useJoinedPath, UserText } from "../../../shared/ui/UserText";
import { ActionsHeader } from "../../../shared/ui/ActionsHeader";
import { DateTimeText } from "../../../shared/ui/DateTimeText";
import { fromDataTransfer } from "../../../shared/upload/pick";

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
  | { kind: "delete"; selection: Selection };

export interface FilesPageProps {
  /** The page header, given the page's own actions and the breadcrumb steps after the dashboard. */
  header: (actions: ReactNode, crumbs: readonly PageCrumb[]) => ReactNode;
  /**
   * Opens the share dialog for the given items; absent hides "Share".
   * `clearSelection` empties the selection once the share exists.
   */
  onShare?: (items: readonly ListItem[], clearSelection: () => void) => void;
}

/** My Files: browse folders, search, and manage files, laid out like Palmr v3. */
export function FilesPage({ header, onShare }: FilesPageProps) {
  const { t, i18n } = useTranslation("files");
  const joinPath = useJoinedPath();
  const { token } = theme.useToken();
  const [params, setParams] = useSearchParams();
  const folderId = params.get("folder");
  // "Create share" on the shares page lands here: shares start from a selection.
  const pickToShare = params.get("pick") === "share";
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
  const presentRenameError = (error: unknown) =>
    t(presentError(error).presentation.i18nKey, { ns: "errors" });
  /** The row whose name is being edited in place (table view). */
  const [renaming, setRenaming] = useState<string | null>(null);
  const [toast, toastHolder] = message.useMessage();
  /** The server picks a free name when the requested one is taken: say so. */
  const announceStoredName = (requested: string, stored: string) => {
    if (stored !== requested) {
      void toast.info(t("name.renamed", { name: stored }));
    }
  };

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
      startDownload(item.id);
    }
  };

  const menuFor = (item: ListItem): MenuProps => ({
    items: [
      // A folder downloads as one ZIP of its tree.
      { key: "download", icon: <IconDownload {...ICON} />, label: t("actions.download") },
      ...(onShare === undefined
        ? []
        : [{ key: "share", icon: <IconShare {...ICON} />, label: t("actions.share") }]),
      { key: "rename", icon: <IconEdit {...ICON} />, label: t("actions.rename") },
      { key: "move", icon: <IconArrowsMove {...ICON} />, label: t("actions.move") },
      { type: "divider" as const },
      { key: "delete", icon: <IconTrash {...ICON} />, label: t("actions.delete"), danger: true },
    ],
    onClick: ({ key, domEvent }) => {
      domEvent.stopPropagation();
      if (key === "download") {
        downloadSelection([item]);
      } else if (key === "share") {
        onShare?.([item], () => {
          setSelected([]);
        });
      } else if (key === "rename") {
        // The table edits the name in place, as in Palmr v3; the grid asks in a dialog.
        if (view === "table") {
          setRenaming(itemKey(item));
        } else {
          setDialog({ kind: "rename", item });
        }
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
  // A phone keeps the name and the actions only; size and date move under the name.
  const phone = Grid.useBreakpoint().sm !== true;

  const nameCell = (item: ListItem) => (
    <Flex align="center" gap={10} style={{ minWidth: 0 }}>
      <OpenFolderIcon
        onOpen={
          item.kind === "folder"
            ? () => {
                open(item);
              }
            : undefined
        }
      >
        <ItemIcon item={item} />
      </OpenFolderIcon>
      <Flex vertical style={{ minWidth: 0 }}>
        <InlineEdit
          value={item.name}
          editing={renaming === itemKey(item)}
          onEditingChange={(editing) => {
            setRenaming(editing ? itemKey(item) : null);
          }}
          required
          selectStem={item.kind === "file"}
          inputLabel={t("name.inputLabel", { name: item.name })}
          editLabel={t("name.edit", { name: item.name })}
          saveLabel={t("rename.submit")}
          cancelLabel={t("actions.cancel")}
          onSave={(name) => {
            rename.mutate(
              { item, name },
              {
                onSuccess: (stored) => {
                  announceStoredName(name, stored);
                },
                onError: (error) => {
                  void toast.error(presentRenameError(error));
                },
              },
            );
          }}
          display={
            <ActionLink
              ellipsis
              onClick={(event) => {
                event.stopPropagation();
                open(item);
              }}
              style={{ color: token.colorText, fontWeight: 500 }}
              title={item.name}
            >
              <UserText>{item.name}</UserText>
            </ActionLink>
          }
        />
        {item.kind === "file" && item.path !== undefined && searching ? (
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }} ellipsis>
            {joinPath([t("breadcrumb.root"), ...item.path.map((step) => step.name)])}
          </Typography.Text>
        ) : null}
        {phone ? (
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }} ellipsis>
            {`${sizeOf(item)} · ${formatDateTime(item.updatedAt, i18n.language)}`}
          </Typography.Text>
        ) : null}
      </Flex>
    </Flex>
  );

  const columns: TableColumnsType<ListItem> = [
    // On a phone only the icon, the name and the actions stay: the name needs the room.
    { key: "name", title: t("columns.name"), render: (_, item) => nameCell(item) },
    {
      key: "description",
      title: t("columns.description"),
      ellipsis: true,
      responsive: ["lg"],
      render: (_, item) => <DescriptionCell item={item} />,
    },
    {
      key: "size",
      title: t("columns.size"),
      width: 120,
      responsive: ["sm"],
      render: (_, item) => sizeOf(item),
    },
    {
      key: "updated",
      title: t("columns.updated"),
      width: 200,
      responsive: ["md"],
      render: (_, item) => <DateTimeText value={item.updatedAt} />,
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("columns.actions")} />,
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
        : joinPath([t("breadcrumb.root"), ...(folder.data?.path ?? []).map((step) => step.name)]),
  };
  const hasFiles = (event: DragEvent) => event.dataTransfer.types.includes("Files");

  const emptyText = searching ? t("empty.search", { query }) : t("empty.folder");

  const body = () => {
    if (listing.isError) {
      return (
        <Flex vertical gap={token.marginSM}>
          <ErrorAlert error={listing.error} />
          <FormActions>
            <Button
              icon={<IconRefresh {...ICON} />}
              size="small"
              onClick={() => void listing.refetch()}
            >
              {t("actions.retry")}
            </Button>
          </FormActions>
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
            <GridTile
              key={itemKey(item)}
              onOpen={() => {
                open(item);
              }}
            >
              <Flex justify="space-between" align="start">
                <ItemIcon item={item} size={44} />
                {actionsButton(item)}
              </Flex>
              <Typography.Text strong ellipsis style={{ display: "block", marginTop: 8 }}>
                <UserText>{item.name}</UserText>
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {sizeOf(item)}
              </Typography.Text>
            </GridTile>
          ))}
        </div>
      );
    }
    // Palmr v3's file table: the shared rounded frame and muted header.
    return (
      <TableFrame testId="files-table-frame">
        <Table<ListItem>
          data-testid="files-table"
          rowKey={itemKey}
          // Fixed layout: a long name is cut with an ellipsis instead of
          // widening the table past the card and pushing the actions off screen.
          tableLayout="fixed"
          columns={columns}
          components={{ header: { cell: TableHeaderCell } }}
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
      </TableFrame>
    );
  };

  const nameDialog = () => {
    if (dialog?.kind === "create") {
      return (
        <NameModal
          title={t("create.title")}
          icon={IconFolderPlus}
          okText={t("create.submit")}
          initialName=""
          onSubmit={async (name) => {
            const created = await createFolder.mutateAsync({
              name,
              parentId: searching ? null : folderId,
            });
            announceStoredName(name, created.name);
          }}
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
          icon={IconEdit}
          okText={t("rename.submit")}
          initialName={item.name}
          selectStem={item.kind === "file"}
          onSubmit={async (name) => {
            announceStoredName(name, await rename.mutateAsync({ item, name }));
          }}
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
      {toastHolder}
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
            icon={<IconCloudUpload {...ICON} />}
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
          uploads.openPanel(uploadTarget);
          // Folders are walked through and keep their tree below the current folder.
          void fromDataTransfer(event.dataTransfer).then((picked) =>
            uploads.add(picked, uploadTarget),
          );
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
            <SearchInput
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
              // design-ok: the toolbar search field, not a card action row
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
              <ViewToggle
                value={view}
                onChange={(value) => {
                  setView(value);
                  remember(VIEW_KEY, value);
                }}
                labels={{ group: t("view.label"), table: t("view.table"), grid: t("view.grid") }}
              />
            </Flex>
          </Flex>
          {folder.isError && !searching ? <ErrorAlert error={folder.error} /> : null}
          {pickToShare && onShare !== undefined && selectedItems.length === 0 ? (
            <Alert
              type="info"
              showIcon
              closable={{
                "aria-label": t("actions.close"),
                onClose: () => {
                  navigate({});
                },
              }}
              title={t("shareHint")}
              data-testid="files-share-hint"
            />
          ) : null}
          {selectedItems.length > 0 ? (
            <SelectionBar
              count={selectedItems.length}
              totalBytes={selectedItems.reduce(
                (sum, item) => sum + (item.kind === "folder" ? item.totalBytes : item.sizeBytes),
                0,
              )}
              onShare={
                onShare === undefined
                  ? undefined
                  : () => {
                      onShare(selectedItems, () => {
                        setSelected([]);
                      });
                    }
              }
              onDownload={() => {
                downloadSelection(selectedItems);
              }}
              onMove={() => {
                setDialog({ kind: "move", selection: selectionOf(selectedItems) });
              }}
              onDelete={() => {
                setDialog({ kind: "delete", selection: selectionOf(selectedItems) });
              }}
              onClear={() => {
                setSelected([]);
              }}
            />
          ) : null}
          {body()}
          {listing.hasNextPage ? (
            <FormActions>
              <Button
                loading={listing.isFetchingNextPage}
                onClick={() => void listing.fetchNextPage()}
              >
                {t("actions.loadMore")}
              </Button>
            </FormActions>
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
    </>
  );
}
