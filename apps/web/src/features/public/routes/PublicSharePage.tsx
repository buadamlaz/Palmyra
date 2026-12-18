import { useQueryClient } from "@tanstack/react-query";
import {
  IconDownload,
  IconFolderOff,
  IconLinkOff,
  IconLock,
  IconLockOpen,
  IconSearch,
  IconShare,
} from "@tabler/icons-react";
import {
  Breadcrumb,
  Button,
  Flex,
  Form,
  Input,
  type InputRef,
  Skeleton,
  Table,
  type TableColumnsType,
  theme,
  Typography,
} from "antd";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { qk } from "../../../shared/api/query-keys";
import { useCaptcha } from "../../../shared/captcha/useCaptcha";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { ActionLink } from "../../../shared/ui/ActionLink";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import {
  type PublicShare,
  type PublicShareEntry,
  startSharedArchive,
  startSharedDownload,
  useAuthorizeShare,
  useOpenGrant,
  usePublicShare,
  useShareItems,
} from "../api/api";
import { PasswordInput } from "../../../shared/ui/PasswordInput";
import { GridTile } from "../../../shared/ui/GridTile";
import { OpenFolderIcon } from "../../../shared/ui/OpenFolderIcon";
import { type ViewMode, ViewToggle } from "../../../shared/ui/ViewToggle";
import { UserText } from "../../../shared/ui/UserText";
import { NoValue } from "../../../shared/ui/NoValue";
import { ActionsHeader } from "../../../shared/ui/ActionsHeader";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

export interface PublicSharePageProps {
  alias: string;
  /** Leaves the dead-end "not available" page. */
  onHome: () => void;
}

function statusOf(error: unknown): number | null {
  return error instanceof ApiError ? error.status : null;
}

/** The card every state of the page sits in, as in the design package. */
function Panel({
  children,
  testId,
  wide = false,
}: {
  children: ReactNode;
  testId: string;
  wide?: boolean;
}) {
  const { token } = theme.useToken();
  return (
    <section
      data-testid={testId}
      style={{
        width: "100%",
        maxWidth: wide ? 1280 : 760,
        boxSizing: "border-box",
        background: token.colorBgContainer,
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG * 1.5,
        boxShadow: token.boxShadowTertiary,
        padding: `clamp(${String(token.paddingLG)}px, 5vw, ${String(token.paddingXL)}px)`,
      }}
    >
      {children}
    </section>
  );
}

function Unavailable({ onHome }: { onHome: () => void }) {
  const { t } = useTranslation("public");
  const { token } = theme.useToken();
  return (
    <Panel testId="share-unavailable">
      <Flex vertical align="center" gap={token.margin} style={{ textAlign: "center" }}>
        <span
          aria-hidden="true"
          style={{
            width: 56,
            height: 56,
            display: "grid",
            placeItems: "center",
            borderRadius: "50%",
            color: token.colorError,
            background: token.colorErrorBg,
          }}
        >
          <IconLinkOff width={28} height={28} />
        </span>
        <Typography.Title level={1} style={{ margin: 0, fontSize: token.fontSizeHeading3 }}>
          {t("unavailable.title")}
        </Typography.Title>
        <Typography.Paragraph type="secondary" style={{ margin: 0, maxWidth: 460 }}>
          {t("unavailable.text")}
        </Typography.Paragraph>
        <Button onClick={onHome}>{t("unavailable.home")}</Button>
      </Flex>
    </Panel>
  );
}

function PasswordGate({ share, alias }: { share: PublicShare; alias: string }) {
  const { t } = useTranslation("public");
  const { token } = theme.useToken();
  const authorize = useAuthorizeShare(alias);
  const captcha = useCaptcha("sharePassword");
  const wrong = statusOf(authorize.error) === 401;
  // The gate is the whole page: the password field takes the keyboard at once.
  const password = useRef<InputRef>(null);
  useEffect(() => {
    password.current?.focus({ preventScroll: true });
  }, []);
  return (
    <Panel testId="share-password">
      <Flex vertical gap={token.margin}>
        <Flex vertical align="center" gap={token.marginSM} style={{ textAlign: "center" }}>
          <span
            aria-hidden="true"
            style={{
              width: 56,
              height: 56,
              display: "grid",
              placeItems: "center",
              borderRadius: "50%",
              color: token.colorPrimary,
              background: token.colorPrimaryBg,
            }}
          >
            <IconLock width={26} height={26} />
          </span>
          <Typography.Title level={1} style={{ margin: 0, fontSize: token.fontSizeHeading3 }}>
            {t("password.title")}
          </Typography.Title>
          <Typography.Text type="secondary">
            {share.name === null
              ? t("password.textUnnamed")
              : t("password.text", { name: share.name })}
          </Typography.Text>
        </Flex>
        <Form
          layout="vertical"
          requiredMark={false}
          onFinish={(values: { password: string }) => {
            if (!captcha.passed()) {
              return;
            }
            authorize.mutate(
              { password: values.password, captcha: captcha.answer },
              { onError: captcha.renew },
            );
          }}
          style={{ maxWidth: 380, width: "100%", marginInline: "auto" }}
        >
          <Form.Item
            name="password"
            label={t("password.label")}
            rules={[{ required: true, message: t("password.required") }]}
            {...(wrong ? { validateStatus: "error" as const, help: t("password.wrong") } : {})}
          >
            <PasswordInput ref={password} autoComplete="off" maxLength={256} />
          </Form.Item>
          {authorize.error !== null && !wrong ? (
            <div style={{ marginBottom: token.margin }}>
              <ErrorAlert error={authorize.error} />
            </div>
          ) : null}
          {captcha.field}
          <Button
            icon={<IconLockOpen {...ICON} />}
            type="primary"
            htmlType="submit"
            block
            loading={authorize.isPending}
          >
            {t("password.submit")}
          </Button>
        </Form>
      </Flex>
    </Panel>
  );
}

const VIEW_KEY = "palmyra.public.view";

function readViewMode(): ViewMode {
  try {
    return window.localStorage.getItem(VIEW_KEY) === "grid" ? "grid" : "table";
  } catch {
    return "table";
  }
}

function rememberView(view: ViewMode) {
  try {
    window.localStorage.setItem(VIEW_KEY, view);
  } catch {
    // Private browsing: the choice lasts until reload.
  }
}

const entryKey = (item: PublicShareEntry) => `${item.kind}:${item.id}`;

/**
 * The shared files, laid out like Palmr v3's share page: the title with
 * "Download all", the dates, then a breadcrumb, a search box and the same
 * table or grid as My Files.
 */
function Listing({
  share,
  alias,
  onGrantLost,
}: {
  share: PublicShare;
  alias: string;
  onGrantLost: () => void;
}) {
  const { t, i18n } = useTranslation("public");
  const { token } = theme.useToken();
  const [params, setParams] = useSearchParams();
  const folder = params.get("folder");
  const items = useShareItems(alias, folder, true);
  const [view, setView] = useState<ViewMode>(readViewMode);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [seenFolder, setSeenFolder] = useState(folder);
  const title = share.name ?? t("untitled");
  const language = i18n.language;

  // A new folder starts with nothing selected and no filter.
  if (seenFolder !== folder) {
    setSeenFolder(folder);
    setSelected([]);
    setQuery("");
  }

  const open = (id: string | null) => {
    const next = new URLSearchParams(params);
    if (id === null) {
      next.delete("folder");
    } else {
      next.set("folder", id);
    }
    setParams(next);
  };

  const data = items.data;
  const needle = query.trim().toLocaleLowerCase(language);
  const visible = useMemo(
    () =>
      (data?.items ?? []).filter(
        (item) => needle === "" || item.name.toLocaleLowerCase(language).includes(needle),
      ),
    [data, needle, language],
  );
  const chosen = visible.filter((item) => selected.includes(entryKey(item)));

  const download = (picked: readonly PublicShareEntry[]) => {
    if (picked.length === 1 && picked[0]?.kind === "file") {
      startSharedDownload(alias, picked[0].id);
      return;
    }
    startSharedArchive(alias, {
      fileIds: picked.filter((item) => item.kind === "file").map((item) => item.id),
      folderIds: picked.filter((item) => item.kind === "folder").map((item) => item.id),
    });
  };

  const activate = (item: PublicShareEntry) => {
    if (item.kind === "folder") {
      open(item.id);
    }
  };

  const sizeOf = (item: PublicShareEntry) =>
    item.sizeBytes === null ? <NoValue /> : formatBytes(item.sizeBytes, language);

  const actions = (item: PublicShareEntry) => (
    <Flex justify="end" gap={token.marginXXS}>
      <Button
        type="text"
        size="small"
        icon={<IconDownload {...ICON} />}
        aria-label={t("actions.downloadNamed", { name: item.name })}
        title={t("actions.downloadNamed", { name: item.name })}
        onClick={(event) => {
          event.stopPropagation();
          download([item]);
        }}
      />
    </Flex>
  );

  const nameCell = (item: PublicShareEntry) => (
    <Flex align="center" gap={token.marginSM} style={{ minWidth: 0 }}>
      <OpenFolderIcon
        onOpen={
          item.kind === "folder"
            ? () => {
                open(item.id);
              }
            : undefined
        }
      >
        <FileTypeIcon
          contentType={item.kind === "folder" ? null : (item.mimeType ?? "")}
          size={22}
        />
      </OpenFolderIcon>
      {item.kind === "folder" ? (
        <ActionLink
          strong
          ellipsis
          style={{ color: token.colorText }}
          onClick={() => {
            open(item.id);
          }}
        >
          <UserText>{item.name}</UserText>
        </ActionLink>
      ) : (
        <Typography.Text strong ellipsis title={item.name}>
          <UserText>{item.name}</UserText>
        </Typography.Text>
      )}
    </Flex>
  );

  const columns: TableColumnsType<PublicShareEntry> = [
    { key: "name", title: t("columns.name"), ellipsis: true, render: (_, item) => nameCell(item) },
    {
      key: "description",
      title: t("columns.description"),
      ellipsis: true,
      responsive: ["lg"],
      render: (_, item) =>
        item.description === null ? (
          <NoValue />
        ) : (
          <Typography.Text title={item.description}>
            <UserText>{item.description}</UserText>
          </Typography.Text>
        ),
    },
    {
      key: "size",
      title: t("columns.size"),
      width: 120,
      responsive: ["sm"],
      render: (_, item) => sizeOf(item),
    },
    {
      key: "created",
      title: t("columns.created"),
      width: 190,
      responsive: ["xl"],
      render: (_, item) => formatDateTime(item.createdAt, language),
    },
    {
      key: "updated",
      title: t("columns.updated"),
      width: 190,
      responsive: ["md"],
      render: (_, item) => formatDateTime(item.updatedAt, language),
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("columns.actions")} />,
      width: 100,
      render: (_, item) => actions(item),
    },
  ];

  const body = () => {
    if (items.isError) {
      return statusOf(items.error) === 401 ? (
        <Flex vertical gap={token.marginSM} align="start">
          <Typography.Text type="secondary">{t("grantLost")}</Typography.Text>
          <Button type="primary" onClick={onGrantLost}>
            {t("actions.reopen")}
          </Button>
        </Flex>
      ) : (
        <ErrorAlert error={items.error} />
      );
    }
    if (data === undefined) {
      return <Skeleton active paragraph={{ rows: 5 }} />;
    }
    if (visible.length === 0) {
      return (
        <Flex
          vertical
          align="center"
          gap={token.marginXS}
          style={{ paddingBlock: token.paddingXL * 1.5 }}
        >
          <IconFolderOff
            aria-hidden="true"
            width={72}
            height={72}
            color={token.colorTextQuaternary}
          />
          <Typography.Text strong>
            {needle !== ""
              ? t("empty.search")
              : folder === null
                ? t("empty.title")
                : t("empty.folder")}
          </Typography.Text>
          {needle === "" && folder === null ? (
            <Typography.Text type="secondary">{t("empty.text")}</Typography.Text>
          ) : null}
        </Flex>
      );
    }
    if (view === "grid") {
      return (
        <div
          data-testid="share-grid"
          style={{
            display: "grid",
            gap: token.marginSM,
            gridTemplateColumns: "repeat(auto-fill, minmax(160px, 1fr))",
          }}
        >
          {visible.map((item) => (
            <GridTile
              key={entryKey(item)}
              onOpen={() => {
                activate(item);
              }}
            >
              <Flex justify="space-between" align="start">
                <FileTypeIcon
                  contentType={item.kind === "folder" ? null : (item.mimeType ?? "")}
                  size={44}
                />
                {actions(item)}
              </Flex>
              <Typography.Text strong ellipsis style={{ display: "block", marginTop: 8 }}>
                <UserText>{item.name}</UserText>
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {item.kind === "folder" && item.sizeBytes === null ? t("folder") : sizeOf(item)}
              </Typography.Text>
            </GridTile>
          ))}
        </div>
      );
    }

    return (
      <TableFrame>
        <Table<PublicShareEntry>
          data-testid="share-items"
          rowKey={entryKey}
          columns={columns}
          components={{ header: { cell: TableHeaderCell } }}
          dataSource={visible}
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
              activate(item);
            },
          })}
        />
      </TableFrame>
    );
  };

  const dates = [
    share.ownerName === null ? null : t("sharedBy", { name: share.ownerName }),
    t("created", { date: formatDateTime(share.createdAt, language) }),
    share.expiresAt === null
      ? null
      : t("expires", { date: formatDateTime(share.expiresAt, language) }),
  ].filter((part) => part !== null);

  return (
    <Panel testId="share-public" wide>
      <Flex vertical gap={token.marginLG}>
        <Flex vertical gap={token.marginXS}>
          <Flex justify="space-between" align="center" gap={token.margin} wrap>
            <Flex align="center" gap={token.marginXS} style={{ minWidth: 0 }}>
              <IconShare
                aria-hidden="true"
                width={24}
                height={24}
                color={token.colorTextSecondary}
              />
              <Typography.Title
                level={1}
                ellipsis
                style={{ margin: 0, fontSize: token.fontSizeHeading3, fontWeight: 600 }}
              >
                {title}
              </Typography.Title>
            </Flex>
            {share.itemCount > 0 ? (
              <Button
                type="primary"
                icon={<IconDownload {...ICON} />}
                onClick={() => {
                  startSharedArchive(alias, { fileIds: [], folderIds: [] });
                }}
              >
                {t("actions.downloadAll")}
              </Button>
            ) : null}
          </Flex>
          {share.description === null ? null : (
            <Typography.Paragraph type="secondary" style={{ margin: 0, whiteSpace: "pre-line" }}>
              <UserText>{share.description}</UserText>
            </Typography.Paragraph>
          )}
          <Flex gap={token.margin} wrap style={{ fontSize: token.fontSizeSM }}>
            {dates.map((part) => (
              <Typography.Text key={part} type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {part}
              </Typography.Text>
            ))}
          </Flex>
        </Flex>

        <Flex vertical gap={token.margin}>
          <Flex justify="space-between" align="center" gap={token.marginSM} wrap>
            <Breadcrumb
              items={[
                {
                  key: "root",
                  title: (
                    <ActionLink
                      onClick={() => {
                        open(null);
                      }}
                      style={{ display: "inline-flex", alignItems: "center", gap: 4 }}
                    >
                      <IconShare {...ICON} />
                      {t("root")}
                    </ActionLink>
                  ),
                },
                ...(data?.path ?? []).map((step, index, path) => ({
                  key: step.id,
                  title:
                    index === path.length - 1 ? (
                      <span aria-current="page">
                        <UserText>{step.name}</UserText>
                      </span>
                    ) : (
                      <ActionLink
                        onClick={() => {
                          open(step.id);
                        }}
                      >
                        <UserText>{step.name}</UserText>
                      </ActionLink>
                    ),
                })),
              ]}
            />
            <Flex gap={token.marginXS} align="center" style={{ flex: "0 1 400px" }}>
              <Input
                allowClear
                prefix={<IconSearch {...ICON} />}
                placeholder={t("search")}
                aria-label={t("search")}
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                }}
              />
              <ViewToggle
                value={view}
                onChange={(next) => {
                  setView(next);
                  rememberView(next);
                }}
                labels={{ group: t("view.label"), table: t("view.table"), grid: t("view.grid") }}
              />
            </Flex>
          </Flex>

          {chosen.length > 0 ? (
            <Flex
              align="center"
              justify="space-between"
              gap={token.marginSM}
              wrap
              style={{
                padding: `${String(token.paddingXS)}px ${String(token.paddingSM)}px`,
                borderRadius: token.borderRadiusLG,
                background: token.colorPrimaryBg,
              }}
            >
              <Typography.Text strong>{t("selected", { count: chosen.length })}</Typography.Text>
              <Flex gap={token.marginXS}>
                <Button
                  size="small"
                  onClick={() => {
                    setSelected([]);
                  }}
                >
                  {t("actions.clearSelection")}
                </Button>
                <Button
                  size="small"
                  type="primary"
                  icon={<IconDownload {...ICON} />}
                  onClick={() => {
                    download(chosen);
                  }}
                >
                  {t("actions.downloadSelected")}
                </Button>
              </Flex>
            </Flex>
          ) : null}

          {body()}
        </Flex>
      </Flex>
    </Panel>
  );
}

/**
 * The public page of a share, `/s/{alias}` (design package 05 and 06): a
 * password gate when the share has one, then the shared files.
 */
export function PublicSharePage({ alias, onHome }: PublicSharePageProps) {
  const { token } = theme.useToken();
  const client = useQueryClient();
  const meta = usePublicShare(alias);
  const share = meta.data;
  const authorize = useOpenGrant(
    alias,
    share !== undefined && !share.granted && !share.passwordRequired,
  );

  if (meta.isError || statusOf(authorize.error) === 404) {
    return statusOf(meta.error) === 404 || statusOf(authorize.error) === 404 ? (
      <Unavailable onHome={onHome} />
    ) : (
      <Panel testId="share-error">
        <ErrorAlert error={meta.error ?? authorize.error} />
      </Panel>
    );
  }
  if (share === undefined || (!share.granted && !share.passwordRequired)) {
    return (
      <Panel testId="share-loading">
        {authorize.isError ? (
          <ErrorAlert error={authorize.error} />
        ) : (
          <Flex vertical gap={token.margin}>
            <Skeleton active title paragraph={{ rows: 1 }} />
            <Skeleton active avatar paragraph={{ rows: 3 }} />
          </Flex>
        )}
      </Panel>
    );
  }
  if (!share.granted) {
    return <PasswordGate share={share} alias={alias} />;
  }
  return (
    <Listing
      share={share}
      alias={alias}
      onGrantLost={() => {
        // The grant expired or the owner changed the password: start again.
        void client.invalidateQueries({ queryKey: qk.public.share(alias) });
      }}
    />
  );
}
