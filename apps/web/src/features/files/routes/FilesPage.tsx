import {
  IconDots,
  IconDownload,
  IconEye,
  IconFolderPlus,
  IconFolderSymlink,
  IconHome,
  IconLayoutGrid,
  IconPencil,
  IconTable,
  IconTrash,
} from "@tabler/icons-react";
import {
  Breadcrumb,
  Button,
  Card,
  Dropdown,
  Empty,
  Flex,
  Input,
  type MenuProps,
  Segmented,
  Skeleton,
  Table,
  type TableColumnsType,
  Typography,
  theme,
} from "antd";
import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import { useCreateFolder, useRename } from "../api/mutations";
import { useBrowse, useFolder, useSearch } from "../api/queries";
import { DeleteModal } from "../components/DeleteModal";
import { ItemIcon, startDownload } from "../components/fileKinds";
import { MoveModal } from "../components/MoveModal";
import { NameModal } from "../components/NameModal";
import { PreviewModal } from "../components/PreviewModal";
import { type FileItem, itemKey, type ListItem, type Selection, selectionOf } from "../types";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;
const VIEW_KEY = "files-view-mode";
type ViewMode = "table" | "grid";

function readViewMode(): ViewMode {
  try {
    return window.localStorage.getItem(VIEW_KEY) === "grid" ? "grid" : "table";
  } catch {
    return "table";
  }
}

type Dialog =
  | { kind: "create" }
  | { kind: "rename"; item: ListItem }
  | { kind: "move"; selection: Selection }
  | { kind: "delete"; selection: Selection }
  | { kind: "preview"; file: FileItem };

export interface FilesPageProps {
  /** The page header, given the page's own actions. */
  header: (actions: ReactNode) => ReactNode;
}

/** My Files: browse folders, search, and manage files, laid out like Palmr v3. */
export function FilesPage({ header }: FilesPageProps) {
  const { t, i18n } = useTranslation("files");
  const { token } = theme.useToken();
  const [params, setParams] = useSearchParams();
  const folderId = params.get("folder");
  const query = (params.get("q") ?? "").trim();
  const searching = query.length > 0;
  const [draft, setDraft] = useState(query);
  const [view, setView] = useState<ViewMode>(readViewMode);
  const [selected, setSelected] = useState<string[]>([]);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [seenLocation, setSeenLocation] = useState(`${folderId ?? ""}|${query}`);

  // A new folder or search starts with nothing selected.
  const location = `${folderId ?? ""}|${query}`;
  if (seenLocation !== location) {
    setSeenLocation(location);
    setSelected([]);
    setDraft(query);
  }

  const browse = useBrowse(folderId, !searching);
  const search = useSearch(query, searching);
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
      <span
        style={{
          color: item.kind === "folder" ? token.colorPrimary : token.colorTextSecondary,
          fontSize: 20,
          display: "inline-flex",
        }}
      >
        <ItemIcon item={item} />
      </span>
      <Flex vertical style={{ minWidth: 0 }}>
        <Typography.Link
          ellipsis
          onClick={(event) => {
            event.stopPropagation();
            open(item);
          }}
          style={{ color: token.colorText }}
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

  const crumbs = [
    {
      key: "root",
      title: (
        <a
          href="?"
          onClick={(event) => {
            event.preventDefault();
            navigate({ folder: null, q: null });
          }}
        >
          <Flex align="center" gap={4} component="span">
            <IconHome {...ICON} />
            {t("breadcrumb.root")}
          </Flex>
        </a>
      ),
    },
    ...(searching
      ? [{ key: "search", title: t("search.results", { query }) }]
      : (folder.data?.path ?? []).map((step, index, path) => ({
          key: step.id,
          title:
            index === path.length - 1 ? (
              <span aria-current="page">{step.name}</span>
            ) : (
              <a
                href={`?folder=${encodeURIComponent(step.id)}`}
                onClick={(event) => {
                  event.preventDefault();
                  navigate({ folder: step.id, q: null });
                }}
              >
                {step.name}
              </a>
            ),
        }))),
  ];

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
                <span
                  style={{
                    fontSize: 36,
                    color: item.kind === "folder" ? token.colorPrimary : token.colorTextSecondary,
                    display: "inline-flex",
                  }}
                >
                  <ItemIcon item={item} />
                </span>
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
    return (
      <Table<ListItem>
        data-testid="files-table"
        rowKey={itemKey}
        columns={columns}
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
        <Button
          icon={<IconFolderPlus {...ICON} />}
          onClick={() => {
            setDialog({ kind: "create" });
          }}
        >
          {t("actions.createFolder")}
        </Button>,
      )}
      <Card data-testid="files-page">
        <Flex vertical gap={token.marginMD}>
          <Flex justify="space-between" align="center" gap={token.marginSM} wrap>
            <Typography.Title level={2} style={{ margin: 0, fontSize: token.fontSizeHeading4 }}>
              {t("title")}
            </Typography.Title>
            <Flex gap={token.marginSM} align="center" wrap>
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
                style={{ width: 260 }}
              />
              <Segmented<ViewMode>
                aria-label={t("view.label")}
                value={view}
                onChange={(value) => {
                  setView(value);
                  try {
                    window.localStorage.setItem(VIEW_KEY, value);
                  } catch {
                    // Private browsing: the choice lasts until reload.
                  }
                }}
                options={[
                  { value: "table", icon: <IconTable {...ICON} />, title: t("view.table") },
                  { value: "grid", icon: <IconLayoutGrid {...ICON} />, title: t("view.grid") },
                ]}
              />
            </Flex>
          </Flex>
          <nav aria-label={t("breadcrumb.label")}>
            <Breadcrumb items={crumbs} />
          </nav>
          {folder.isError && !searching ? <ErrorAlert error={folder.error} /> : null}
          {selectedItems.length > 0 ? (
            <Flex
              align="center"
              gap={token.marginSM}
              wrap
              data-testid="files-selection"
              style={{
                padding: token.paddingXS,
                background: token.colorPrimaryBg,
                borderRadius: token.borderRadius,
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
