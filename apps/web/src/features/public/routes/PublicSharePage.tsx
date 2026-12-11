import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  IconClock,
  IconDownload,
  IconEye,
  IconFolderOpen,
  IconLinkOff,
  IconLock,
} from "@tabler/icons-react";
import {
  Breadcrumb,
  Button,
  Empty,
  Flex,
  Form,
  Input,
  Modal,
  Skeleton,
  Tag,
  theme,
  Typography,
} from "antd";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { FileTypeIcon, previewKind } from "../../../shared/ui/FileTypeIcon";
import {
  type PublicShare,
  type PublicShareEntry,
  sharedPreviewUrl,
  startSharedDownload,
  useAuthorizeShare,
  useOpenGrant,
  usePublicShare,
  useShareItems,
} from "../api/api";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

export interface PublicSharePageProps {
  alias: string;
  /** Leaves the dead-end "not available" page. */
  onHome: () => void;
}

function statusOf(error: unknown): number | null {
  return error instanceof ApiError ? error.status : null;
}

function expiresIn(expiresAt: string, language: string): string {
  const ms = new Date(expiresAt).getTime() - Date.now();
  const hours = ms / 3_600_000;
  const format = new Intl.RelativeTimeFormat(language, { numeric: "auto" });
  if (hours < 1) {
    return format.format(Math.max(1, Math.ceil(ms / 60_000)), "minute");
  }
  if (hours < 48) {
    return format.format(Math.ceil(hours), "hour");
  }
  return format.format(Math.ceil(hours / 24), "day");
}

/** The card every state of the page sits in, as in the design package. */
function Panel({ children, testId }: { children: ReactNode; testId: string }) {
  const { token } = theme.useToken();
  return (
    <section
      data-testid={testId}
      style={{
        width: "100%",
        maxWidth: 760,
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
  const wrong = statusOf(authorize.error) === 401;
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
            authorize.mutate(values.password);
          }}
          style={{ maxWidth: 380, width: "100%", marginInline: "auto" }}
        >
          <Form.Item
            name="password"
            label={t("password.label")}
            rules={[{ required: true, message: t("password.required") }]}
            {...(wrong ? { validateStatus: "error" as const, help: t("password.wrong") } : {})}
          >
            <Input.Password autoComplete="off" maxLength={256} />
          </Form.Item>
          {authorize.error !== null && !wrong ? (
            <div style={{ marginBottom: token.margin }}>
              <ErrorAlert error={authorize.error} />
            </div>
          ) : null}
          <Button type="primary" htmlType="submit" block loading={authorize.isPending}>
            {t("password.submit")}
          </Button>
        </Form>
      </Flex>
    </Panel>
  );
}

function TextPreview({ url }: { url: string }) {
  const { token } = theme.useToken();
  const text = useQuery({
    queryKey: ["public-share", "preview-text", url],
    queryFn: async ({ signal }) => {
      const response = await fetch(url, { credentials: "same-origin", signal });
      if (!response.ok) {
        throw new Error(String(response.status));
      }
      return response.text();
    },
    gcTime: 0,
    retry: false,
  });
  if (text.isError) {
    return <ErrorAlert error={text.error} />;
  }
  if (text.data === undefined) {
    return <Skeleton active />;
  }
  return (
    <pre
      style={{
        margin: 0,
        maxHeight: "65vh",
        overflow: "auto",
        padding: token.padding,
        background: token.colorFillTertiary,
        borderRadius: token.borderRadius,
        fontSize: token.fontSizeSM,
        whiteSpace: "pre-wrap",
        wordBreak: "break-word",
      }}
    >
      {text.data}
    </pre>
  );
}

function PreviewModal({
  alias,
  file,
  onClose,
}: {
  alias: string;
  file: PublicShareEntry;
  onClose: () => void;
}) {
  const { t } = useTranslation("public");
  const url = sharedPreviewUrl(alias, file.id);
  const media = { maxWidth: "100%", maxHeight: "70vh", display: "block", margin: "0 auto" };
  const body = () => {
    switch (previewKind(file.mimeType ?? "")) {
      case "image":
        return <img src={url} alt={file.name} style={media} />;
      case "video":
        return (
          <video src={url} controls preload="metadata" style={media}>
            <track kind="captions" />
          </video>
        );
      case "audio":
        return (
          <audio src={url} controls preload="metadata" style={{ width: "100%" }}>
            <track kind="captions" />
          </audio>
        );
      case "pdf":
        return (
          <iframe
            src={url}
            title={file.name}
            sandbox=""
            style={{ width: "100%", height: "70vh", border: 0 }}
          />
        );
      case "text":
        return <TextPreview url={url} />;
      case null:
        return (
          <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t("preview.unavailable")} />
        );
    }
  };
  return (
    <Modal
      open
      title={file.name}
      width={960}
      onCancel={onClose}
      destroyOnHidden
      footer={[
        <Button
          key="download"
          icon={<IconDownload {...ICON} />}
          onClick={() => {
            startSharedDownload(alias, file.id);
          }}
        >
          {t("actions.download")}
        </Button>,
        <Button key="close" type="primary" onClick={onClose}>
          {t("actions.close")}
        </Button>,
      ]}
    >
      {body()}
    </Modal>
  );
}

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
  const [previewing, setPreviewing] = useState<PublicShareEntry | null>(null);
  const title = share.name ?? t("untitled");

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

  return (
    <Panel testId="share-public">
      <Flex vertical gap={token.margin}>
        <Flex vertical gap={token.marginXXS}>
          <Typography.Title level={1} style={{ margin: 0, fontSize: token.fontSizeHeading3 }}>
            {title}
          </Typography.Title>
          <Typography.Text type="secondary">
            {[
              share.ownerName === null ? null : t("sharedBy", { name: share.ownerName }),
              t("itemCount", { count: share.itemCount }),
            ]
              .filter((part) => part !== null)
              .join(" · ")}
          </Typography.Text>
        </Flex>
        {share.description === null ? null : (
          <Typography.Paragraph style={{ margin: 0, whiteSpace: "pre-line" }}>
            {share.description}
          </Typography.Paragraph>
        )}
        {share.expiresAt === null ? null : (
          <Flex gap={token.marginXS} wrap>
            <Tag color="warning" icon={<IconClock {...ICON} width={12} height={12} />}>
              {t("expires", { time: expiresIn(share.expiresAt, i18n.language) })}
            </Tag>
          </Flex>
        )}

        {data !== undefined && data.folder !== null ? (
          <Breadcrumb
            items={[
              {
                key: "root",
                title: (
                  <Typography.Link
                    onClick={() => {
                      open(null);
                    }}
                  >
                    {title}
                  </Typography.Link>
                ),
              },
              ...data.path.map((step, index) => ({
                key: step.id,
                title:
                  index === data.path.length - 1 ? (
                    step.name
                  ) : (
                    <Typography.Link
                      onClick={() => {
                        open(step.id);
                      }}
                    >
                      {step.name}
                    </Typography.Link>
                  ),
              })),
            ]}
          />
        ) : null}

        {items.isError ? (
          statusOf(items.error) === 401 ? (
            <Flex vertical gap={token.marginSM} align="start">
              <Typography.Text type="secondary">{t("grantLost")}</Typography.Text>
              <Button type="primary" onClick={onGrantLost}>
                {t("actions.reopen")}
              </Button>
            </Flex>
          ) : (
            <ErrorAlert error={items.error} />
          )
        ) : data === undefined ? (
          <Skeleton active avatar paragraph={{ rows: 4 }} />
        ) : data.items.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description={
              <Flex vertical gap={2}>
                <Typography.Text strong>{t("empty.title")}</Typography.Text>
                <Typography.Text type="secondary">{t("empty.text")}</Typography.Text>
              </Flex>
            }
          />
        ) : (
          <ul data-testid="share-items" style={{ listStyle: "none", margin: 0, padding: 0 }}>
            {data.items.map((item) => {
              const isFolder = item.kind === "folder";
              const canPreview = !isFolder && previewKind(item.mimeType ?? "") !== null;
              return (
                <li
                  key={`${item.kind}:${item.id}`}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: token.marginSM,
                    paddingBlock: token.paddingSM,
                    borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
                  }}
                >
                  <FileTypeIcon contentType={isFolder ? null : (item.mimeType ?? "")} size={36} />
                  <Flex vertical style={{ flex: 1, minWidth: 0 }}>
                    {isFolder ? (
                      <Typography.Link
                        strong
                        ellipsis
                        style={{ color: token.colorText }}
                        onClick={() => {
                          open(item.id);
                        }}
                      >
                        {item.name}
                      </Typography.Link>
                    ) : (
                      <Typography.Text strong ellipsis>
                        {item.name}
                      </Typography.Text>
                    )}
                    <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                      {isFolder ? t("folder") : formatBytes(item.sizeBytes ?? 0, i18n.language)}
                    </Typography.Text>
                  </Flex>
                  {canPreview ? (
                    <Button
                      type="text"
                      icon={<IconEye {...ICON} />}
                      aria-label={t("actions.preview", { name: item.name })}
                      title={t("actions.preview", { name: item.name })}
                      onClick={() => {
                        setPreviewing(item);
                      }}
                    />
                  ) : null}
                  {isFolder ? (
                    <Button
                      icon={<IconFolderOpen {...ICON} />}
                      onClick={() => {
                        open(item.id);
                      }}
                    >
                      {t("actions.open")}
                    </Button>
                  ) : (
                    <Button
                      icon={<IconDownload {...ICON} />}
                      aria-label={t("actions.downloadNamed", { name: item.name })}
                      onClick={() => {
                        startSharedDownload(alias, item.id);
                      }}
                    >
                      {t("actions.download")}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </Flex>
      {previewing === null ? null : (
        <PreviewModal
          alias={alias}
          file={previewing}
          onClose={() => {
            setPreviewing(null);
          }}
        />
      )}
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
        void client.invalidateQueries({ queryKey: ["public-share", alias] });
      }}
    />
  );
}
