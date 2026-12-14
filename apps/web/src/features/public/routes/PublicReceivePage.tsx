import {
  IconCircleCheck,
  IconClock,
  IconCloudUpload,
  IconDatabase,
  IconFileCheck,
  IconFiles,
  IconInbox,
  IconLinkOff,
  IconLock,
  IconRefresh,
  IconRuler,
  IconX,
} from "@tabler/icons-react";
import {
  Alert,
  Button,
  Flex,
  Form,
  Input,
  Progress,
  Skeleton,
  theme,
  Typography,
  Upload,
} from "antd";
import { type ReactNode, useEffect, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import { FileTypeIcon } from "../../../shared/ui/FileTypeIcon";
import { isActive, UploadManager } from "../../../shared/upload/engine";
import {
  extensionOf,
  receiveBackend,
  useFinishUpload,
  usePublicReceive,
  useStartUpload,
} from "../api/receive";
import { PasswordInput } from "../../../shared/ui/PasswordInput";
import { UserText } from "../../../shared/ui/UserText";
import { glassSurface, useOnPublicPhoto, usePublicPhoto } from "../../../shared/ui/publicFrame";
import backdropPhoto from "../receive-backdrop.webp";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

export interface PublicReceivePageProps {
  alias: string;
  /** Leaves the dead-end "not available" page. */
  onHome: () => void;
}

interface Details {
  name: string;
  email: string;
  note: string;
  password: string;
}

interface Picked {
  key: string;
  file: File;
  problem: string | null;
}

/** One limit of the link, shown as its own piece. */
interface Rule {
  key: string;
  icon: typeof IconClock;
  text: string;
  /** Only the list of accepted types may break inside itself. */
  wraps?: boolean;
}

function statusOf(error: unknown): number | null {
  return error instanceof ApiError ? error.status : null;
}

function Panel({ children, testId }: { children: ReactNode; testId: string }) {
  const { token } = theme.useToken();
  // Over the photo the card is frosted glass (WeTransfer style), a bit narrower.
  const onPhoto = useOnPublicPhoto();
  return (
    <section
      data-testid={testId}
      data-surface={onPhoto ? "glass" : "card"}
      style={{
        width: "100%",
        maxWidth: onPhoto ? 520 : 640,
        boxSizing: "border-box",
        ...(onPhoto
          ? { ...glassSurface(token, 78), boxShadow: "0 24px 64px rgba(0, 0, 0, 0.45)" }
          : {
              background: token.colorBgContainer,
              border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
              boxShadow: token.boxShadowTertiary,
            }),
        borderRadius: token.borderRadiusLG * 1.5,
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
    <Panel testId="receive-unavailable">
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
          {t("receive.unavailable.title")}
        </Typography.Title>
        <Typography.Paragraph type="secondary" style={{ margin: 0, maxWidth: 460 }}>
          {t("receive.unavailable.text")}
        </Typography.Paragraph>
        <Button onClick={onHome}>{t("unavailable.home")}</Button>
      </Flex>
    </Panel>
  );
}

let counter = 0;
function nextKey(): string {
  counter += 1;
  return `pick-${String(counter)}`;
}

/**
 * The public upload page of a receive link, `/r/{alias}`: the link's name and
 * rules, the uploader's details, a drop zone and per-file progress.
 */
export function PublicReceivePage({ alias, onHome }: PublicReceivePageProps) {
  const { t, i18n } = useTranslation("public");
  const { token } = theme.useToken();
  const meta = usePublicReceive(alias);
  const start = useStartUpload(alias);
  const finish = useFinishUpload(alias);
  const finishMutate = finish.mutate;
  const [manager] = useState(() => new UploadManager(receiveBackend(alias)));
  const snapshot = useSyncExternalStore(manager.subscribe, manager.getSnapshot);
  const [form] = Form.useForm<Details>();
  const [picked, setPicked] = useState<Picked[]>([]);
  // The files of the last send, given back when nothing of it landed.
  const [sentPicks, setSentPicks] = useState<Picked[]>([]);
  const [sending, setSending] = useState(false);
  const [done, setDone] = useState(false);
  const [limitError, setLimitError] = useState<string | null>(null);

  // When every file of the batch settled, the session is closed (owner email, audit).
  useEffect(
    () =>
      manager.onFilesLanded(() => {
        if (!manager.getSnapshot().entries.some(isActive)) {
          finishMutate(undefined, {
            onSettled: () => {
              setDone(true);
            },
          });
        }
      }),
    [manager, finishMutate],
  );

  const link = meta.data;
  // The full-background layout: the photo behind the whole public frame.
  usePublicPhoto(link?.layout === "hero" ? backdropPhoto : null);
  if (meta.isError) {
    const status = statusOf(meta.error);
    return status === 404 || status === 410 ? (
      <Unavailable onHome={onHome} />
    ) : (
      <Panel testId="receive-error">
        <ErrorAlert error={meta.error} />
      </Panel>
    );
  }
  if (link === undefined) {
    return (
      <Panel testId="receive-loading">
        <Flex vertical gap={token.margin}>
          <Skeleton active title paragraph={{ rows: 1 }} />
          <Skeleton active paragraph={{ rows: 4 }} />
        </Flex>
      </Panel>
    );
  }

  const entries = snapshot.entries;
  const landed = entries.filter((entry) => entry.state === "done");
  const failed = entries.filter((entry) => entry.state === "error");
  const running = entries.some((entry) => isActive(entry) || entry.state === "paused");
  // Nothing runs and nothing landed (planning refused, every file failed):
  // the session is never finished, so the page offers another try instead.
  const stuck = entries.length > 0 && !running && landed.length === 0;
  const uploading = entries.length > 0 && !stuck;
  // One planning failure is the error of every row: show each error once.
  const problems = [...new Set(failed.map((entry) => entry.error))];
  const sentBytes = entries.reduce((sum, entry) => sum + entry.sent, 0);
  const totalBytes = entries.reduce((sum, entry) => sum + entry.size, 0);
  const ready = picked.filter((pick) => pick.problem === null);
  const title = link.name ?? t("receive.untitled");

  // Each limit is one piece that moves to the next line whole; only the list
  // of accepted types (which can be long) may wrap inside itself.
  const rules: Rule[] = [];
  if (link.allowedExtensions !== null) {
    rules.push({
      key: "types",
      icon: IconFileCheck,
      text: t("receive.rules.types", { list: link.allowedExtensions.join(", ") }),
      wraps: true,
    });
  }
  if (link.maxFileSizeBytes !== null) {
    rules.push({
      key: "size",
      icon: IconRuler,
      text: t("receive.rules.size", { size: formatBytes(link.maxFileSizeBytes, i18n.language) }),
    });
  }
  if (link.remainingFiles !== null) {
    rules.push({
      key: "files",
      icon: IconFiles,
      text: t("receive.rules.files", { n: link.remainingFiles, count: link.remainingFiles }),
    });
  }
  if (link.remainingBytes !== null) {
    rules.push({
      key: "total",
      icon: IconDatabase,
      text: t("receive.rules.total", { size: formatBytes(link.remainingBytes, i18n.language) }),
    });
  }
  if (link.expiresAt !== null) {
    rules.push({
      key: "expires",
      icon: IconClock,
      text: t("receive.rules.expires", { date: formatDateTime(link.expiresAt, i18n.language) }),
    });
  }

  /** Why a file cannot go through this link, checked before anything is sent. */
  const problemOf = (file: File): string | null => {
    if (
      link.allowedExtensions !== null &&
      !link.allowedExtensions.includes(extensionOf(file.name))
    ) {
      return t("receive.problem.type");
    }
    if (link.maxFileSizeBytes !== null && file.size > link.maxFileSizeBytes) {
      return t("receive.problem.size", { size: formatBytes(link.maxFileSizeBytes, i18n.language) });
    }
    if (file.size === 0) {
      return t("receive.problem.empty");
    }
    return null;
  };

  const add = (files: File[]) => {
    setLimitError(null);
    setPicked((current) => [
      ...current,
      ...files.map((file) => ({
        key: nextKey(),
        file,
        problem: problemOf(file),
      })),
    ]);
  };

  const send = async (details: Details) => {
    const files = ready.map((pick) => pick.file);
    if (files.length === 0) {
      return;
    }
    if (link.remainingFiles !== null && files.length > link.remainingFiles) {
      setLimitError(
        t("receive.problem.files", { n: link.remainingFiles, count: link.remainingFiles }),
      );
      return;
    }
    const total = files.reduce((sum, file) => sum + file.size, 0);
    if (link.remainingBytes !== null && total > link.remainingBytes) {
      setLimitError(
        t("receive.problem.total", { size: formatBytes(link.remainingBytes, i18n.language) }),
      );
      return;
    }
    setSending(true);
    try {
      if (!link.sessionActive) {
        const text = (value: string) => (value.trim() === "" ? null : value.trim());
        await start.mutateAsync({
          locale: i18n.language,
          ...(link.passwordRequired ? { password: details.password } : {}),
          ...(link.nameField === "hidden" ? {} : { uploaderName: text(details.name) }),
          ...(link.emailField === "hidden" ? {} : { uploaderEmail: text(details.email) }),
          ...(link.descriptionField === "hidden" ? {} : { description: text(details.note) }),
        });
      }
      setSentPicks(ready);
      setPicked([]);
      await manager.add(files, { folderId: null, label: title });
    } catch {
      // The error is shown from the mutation below.
    } finally {
      setSending(false);
    }
  };

  const wrongPassword =
    start.error instanceof ApiError && start.error.code === "SHARE_PASSWORD_INVALID";

  const card = () => {
    if (done) {
      return (
        <Panel testId="receive-done">
          <Flex vertical align="center" gap={token.margin} style={{ textAlign: "center" }}>
            <IconCircleCheck
              aria-hidden="true"
              width={56}
              height={56}
              color={failed.length === 0 ? token.colorSuccess : token.colorWarning}
            />
            <Typography.Title level={1} style={{ margin: 0, fontSize: token.fontSizeHeading3 }}>
              {failed.length === 0 ? t("receive.done.title") : t("receive.done.partial")}
            </Typography.Title>
            <Typography.Text type="secondary">
              {t("receive.done.text", { n: landed.length, count: landed.length })}
            </Typography.Text>
            <Button
              onClick={() => {
                manager.clearFinished();
                setDone(false);
                start.reset();
                finish.reset();
                void meta.refetch();
              }}
            >
              {t("receive.done.again")}
            </Button>
          </Flex>
        </Panel>
      );
    }
    return (
      <Panel testId="receive-page">
        <Flex vertical gap={token.marginLG}>
          <Flex vertical gap={token.marginXS}>
            <Flex align="center" gap={token.marginSM}>
              <span
                aria-hidden="true"
                style={{
                  width: 44,
                  height: 44,
                  flex: "none",
                  display: "grid",
                  placeItems: "center",
                  borderRadius: token.borderRadiusLG,
                  color: token.colorPrimary,
                  background: token.colorPrimaryBg,
                }}
              >
                <IconInbox width={24} height={24} />
              </span>
              <Typography.Title level={1} style={{ margin: 0, fontSize: token.fontSizeHeading3 }}>
                {title}
              </Typography.Title>
            </Flex>
            {link.description === null ? null : (
              <Typography.Paragraph type="secondary" style={{ margin: 0 }}>
                <UserText>{link.description}</UserText>
              </Typography.Paragraph>
            )}
            {rules.length === 0 ? null : (
              <ul
                data-testid="receive-rules"
                style={{
                  display: "flex",
                  flexWrap: "wrap",
                  gap: `${String(token.marginXXS)}px ${String(token.marginSM)}px`,
                  margin: 0,
                  padding: 0,
                  listStyle: "none",
                  color: token.colorTextSecondary,
                  fontSize: token.fontSizeSM,
                }}
              >
                {rules.map(({ key, icon: Icon, text, wraps = false }) => (
                  <li
                    key={key}
                    data-rule={key}
                    style={{
                      display: "inline-flex",
                      alignItems: "flex-start",
                      gap: token.marginXXS,
                      minWidth: 0,
                      whiteSpace: wraps ? "normal" : "nowrap",
                      overflowWrap: "anywhere",
                    }}
                  >
                    <Icon
                      aria-hidden="true"
                      focusable="false"
                      width={14}
                      height={14}
                      style={{ flex: "none", marginTop: 2 }}
                    />
                    <span>{text}</span>
                  </li>
                ))}
              </ul>
            )}
          </Flex>

          {uploading ? (
            <Flex vertical gap={token.marginSM} data-testid="receive-progress">
              <Typography.Text strong>
                {t("receive.progress.title", {
                  sent: formatBytes(sentBytes, i18n.language),
                  total: formatBytes(totalBytes, i18n.language),
                })}
              </Typography.Text>
              {entries.map((entry) => (
                <Flex key={entry.key} align="center" gap={token.marginSM}>
                  <FileTypeIcon
                    contentType={
                      entry.contentType === "" ? "application/octet-stream" : entry.contentType
                    }
                    size={28}
                  />
                  <Flex vertical style={{ flex: 1, minWidth: 0 }}>
                    <Typography.Text ellipsis>
                      <UserText>{entry.name}</UserText>
                    </Typography.Text>
                    <Progress
                      size="small"
                      percent={entry.size === 0 ? 100 : Math.floor((entry.sent / entry.size) * 100)}
                      status={
                        entry.state === "error"
                          ? "exception"
                          : entry.state === "done"
                            ? "success"
                            : "active"
                      }
                      aria-label={entry.name}
                    />
                    {entry.state === "error" && problems.length > 1 ? (
                      <ErrorAlert error={entry.error} />
                    ) : null}
                  </Flex>
                </Flex>
              ))}
              {problems.length === 1 ? <ErrorAlert error={problems[0]} /> : null}
            </Flex>
          ) : (
            <Form<Details>
              form={form}
              layout="vertical"
              requiredMark="optional"
              initialValues={{ name: "", email: "", note: "", password: "" }}
              onFinish={(values) => {
                void send(values);
              }}
            >
              {stuck ? (
                <Flex vertical gap={token.marginSM} style={{ marginBottom: token.margin }}>
                  <Alert
                    type="error"
                    showIcon
                    title={t("receive.failed.title")}
                    description={t("receive.failed.text")}
                    data-testid="receive-failed"
                  />
                  {problems.map((problem, index) => (
                    <ErrorAlert key={String(index)} error={problem} />
                  ))}
                  <Button
                    icon={<IconRefresh {...ICON} />}
                    onClick={() => {
                      manager.clearFinished();
                      setPicked(sentPicks);
                      setSentPicks([]);
                      start.reset();
                      void meta.refetch();
                    }}
                  >
                    {t("receive.failed.retry")}
                  </Button>
                </Flex>
              ) : null}
              <Upload.Dragger
                multiple
                showUploadList={false}
                beforeUpload={(_file, list) => {
                  // Called once per file with the whole selection: take it on the first call.
                  if (_file === list[0]) {
                    add(list);
                  }
                  return false;
                }}
                {...(link.allowedExtensions === null
                  ? {}
                  : { accept: link.allowedExtensions.map((ext) => `.${ext}`).join(",") })}
                style={{ marginBottom: token.margin }}
              >
                <Flex
                  vertical
                  align="center"
                  gap={token.marginXS}
                  style={{ padding: token.padding }}
                >
                  <IconCloudUpload
                    aria-hidden="true"
                    width={40}
                    height={40}
                    color={token.colorPrimary}
                  />
                  <Typography.Text strong>{t("receive.drop.title")}</Typography.Text>
                  <Typography.Text type="secondary">{t("receive.drop.text")}</Typography.Text>
                </Flex>
              </Upload.Dragger>

              {picked.length === 0 ? null : (
                <Flex vertical gap={token.marginXS} style={{ marginBottom: token.margin }}>
                  {picked.map((pick) => (
                    <Flex key={pick.key} align="center" gap={token.marginSM}>
                      <FileTypeIcon
                        contentType={
                          pick.file.type === "" ? "application/octet-stream" : pick.file.type
                        }
                        size={28}
                      />
                      <Flex vertical style={{ flex: 1, minWidth: 0 }}>
                        <Typography.Text ellipsis>
                          <UserText>{pick.file.name}</UserText>
                        </Typography.Text>
                        <Typography.Text
                          type={pick.problem === null ? "secondary" : "danger"}
                          style={{ fontSize: token.fontSizeSM }}
                        >
                          {pick.problem ?? formatBytes(pick.file.size, i18n.language)}
                        </Typography.Text>
                      </Flex>
                      <Button
                        type="text"
                        size="small"
                        icon={<IconX {...ICON} />}
                        aria-label={t("receive.remove", { name: pick.file.name })}
                        onClick={() => {
                          setPicked((current) => current.filter((item) => item.key !== pick.key));
                        }}
                      />
                    </Flex>
                  ))}
                </Flex>
              )}

              {link.nameField === "hidden" ? null : (
                <Form.Item
                  name="name"
                  label={t("receive.fields.name")}
                  rules={[
                    {
                      required: link.nameField === "required",
                      whitespace: true,
                      message: t("receive.fields.required"),
                    },
                    { max: 100 },
                  ]}
                >
                  <Input autoComplete="name" maxLength={100} />
                </Form.Item>
              )}
              {link.emailField === "hidden" ? null : (
                <Form.Item
                  name="email"
                  label={t("receive.fields.email")}
                  rules={[
                    {
                      required: link.emailField === "required",
                      message: t("receive.fields.required"),
                    },
                    { type: "email", message: t("receive.fields.emailInvalid") },
                  ]}
                >
                  <Input dir="ltr" type="email" autoComplete="email" maxLength={254} />
                </Form.Item>
              )}
              {link.descriptionField === "hidden" ? null : (
                <Form.Item
                  name="note"
                  label={t("receive.fields.note")}
                  rules={[
                    {
                      required: link.descriptionField === "required",
                      whitespace: true,
                      message: t("receive.fields.required"),
                    },
                  ]}
                >
                  {/* Fixed rows, not autoSize: its hidden measuring textarea is styled through an inline style attribute, which the strict CSP blocks, so it showed up on the page. */}
                  <Input.TextArea maxLength={2000} rows={3} />
                </Form.Item>
              )}
              {link.passwordRequired && !link.sessionActive ? (
                <Form.Item
                  name="password"
                  label={
                    <Flex align="center" gap={6}>
                      <IconLock {...ICON} />
                      {t("receive.fields.password")}
                    </Flex>
                  }
                  required
                  rules={[{ required: true, message: t("password.required") }]}
                  {...(wrongPassword
                    ? { validateStatus: "error" as const, help: t("password.wrong") }
                    : {})}
                >
                  <PasswordInput autoComplete="off" maxLength={256} />
                </Form.Item>
              ) : null}

              {limitError === null ? null : (
                <Alert
                  type="warning"
                  showIcon
                  title={limitError}
                  style={{ marginBottom: token.margin }}
                />
              )}
              {start.error !== null && !wrongPassword ? (
                <div style={{ marginBottom: token.margin }}>
                  <ErrorAlert error={start.error} />
                </div>
              ) : null}

              <Button
                icon={<IconCloudUpload {...ICON} />}
                type="primary"
                htmlType="submit"
                block
                size="large"
                loading={sending}
                disabled={ready.length === 0}
              >
                {ready.length === 0
                  ? t("receive.send")
                  : t("receive.sendCount", { n: ready.length, count: ready.length })}
              </Button>
            </Form>
          )}
        </Flex>
      </Panel>
    );
  };

  return card();
}
