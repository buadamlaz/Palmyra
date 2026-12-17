import {
  IconAdjustments,
  IconCalendar,
  IconDownload,
  IconKey,
  IconLink,
  IconLock,
  IconMail,
  IconRuler,
  IconShare,
} from "@tabler/icons-react";
import {
  Alert,
  Button,
  Checkbox,
  Collapse,
  DatePicker,
  Flex,
  Form,
  Input,
  type InputRef,
  InputNumber,
  Modal,
  QRCode,
  Switch,
  Tag,
  theme,
  Typography,
} from "antd";
import dayjs, { type Dayjs } from "dayjs";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { useFocusOnOpen } from "../../../shared/ui/dialogFocus";
import {
  EmailTagsInput,
  emailListRule,
  MAX_LINK_RECIPIENTS,
} from "../../../shared/ui/EmailTagsInput";
import { formatDateTime } from "../../../shared/format/dateTime";
import {
  type ShareDetail,
  shareUrl,
  useCreateShare,
  useLinkPolicy,
  useSetSharePassword,
  useUpdateShare,
} from "../api/api";
import { CopyLinkButton, downloadQr, hasLetterAndDigit, randomPassword } from "./parts";
import { PasswordInput } from "../../../shared/ui/PasswordInput";
import { DialogTitle } from "../../../shared/ui/DialogTitle";
import { scrollingModalBody } from "../../../shared/ui/modalBody";
import { SectionLabel, SectionSummary } from "../../../shared/ui/LinkDetails";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** What the caller picked in My Files. */
export interface ShareableItem {
  id: string;
  kind: "file" | "folder";
  name: string;
  sizeBytes: number;
}

interface Values {
  name: string;
  description: string;
  expiresAt: Dayjs | null;
  maxViews: number | null;
  maxDownloads: number | null;
  protect: boolean;
  password: string;
  alias: string;
  showOwner: boolean;
  recipients: string[];
  notifyOnDownload: boolean;
  deleteOnExpiry: boolean;
}

type Props =
  | {
      mode: "create";
      items: readonly ShareableItem[];
      /** Called once the share exists, e.g. to clear the file selection. */
      onCreated?: () => void;
      onClose: () => void;
    }
  | { mode: "edit"; share: ShareDetail; onClose: () => void };

/** The share dialog: name and description up front, every option folded away, as in the receive-link dialog. */
export function ShareFormModal(props: Props) {
  const { t, i18n } = useTranslation("shares");
  const { token } = theme.useToken();
  const qrBox = useRef<HTMLDivElement>(null);
  const [form] = Form.useForm<Values>();
  const policy = useLinkPolicy();
  const create = useCreateShare();
  const update = useUpdateShare();
  const password = useSetSharePassword();
  const editing = props.mode === "edit";
  const hadPassword = editing && props.share.passwordProtected;
  const maxDays = policy.data?.maxPublicLinkLifetimeDays ?? 0;
  const minPassword = Math.max(8, policy.data?.publicLinkPasswordMinLength ?? 8);
  const [open, setOpen] = useState<string | undefined>(undefined);
  const [created, setCreated] = useState<ShareDetail | null>(null);
  const [qrFailed, setQrFailed] = useState(false);
  const nameInput = useRef<InputRef>(null);
  const focusName = useFocusOnOpen(nameInput);
  // Undefined until the form mounts; the initial values are the share's own.
  const watch = Form.useWatch([], form) as Partial<Values> | undefined;
  const protect = watch?.protect ?? hadPassword;
  const failure = create.error ?? update.error ?? password.error;
  const busy = create.isPending || update.isPending || password.isPending;
  const limited = maxDays > 0;
  const smtp = policy.data?.smtpConfigured ?? false;
  const linkMail = policy.data?.linkMailEnabled ?? true;
  // Recipients are mailed only when a mail server is set up and the
  // administrator lets users mail their links.
  const canMail = smtp && linkMail;
  const recipientsHelp = !linkMail
    ? t("common:linkMail.disabled")
    : smtp
      ? t("form.recipientsHelp")
      : t("form.recipientsNoSmtp");

  const initial: Values = editing
    ? {
        name: props.share.name ?? "",
        description: props.share.description ?? "",
        expiresAt: props.share.expiresAt === null ? null : dayjs(props.share.expiresAt),
        maxViews: props.share.maxViews,
        maxDownloads: props.share.maxDownloads,
        protect: props.share.passwordProtected,
        password: "",
        alias: props.share.alias,
        showOwner: props.share.showOwner,
        recipients: [],
        notifyOnDownload: props.share.notifyOnDownload,
        deleteOnExpiry: props.share.deleteFilesOnExpiry,
      }
    : {
        name: props.items.length === 1 ? (props.items[0]?.name ?? "") : "",
        description: "",
        expiresAt: limited ? dayjs().add(maxDays, "day").startOf("minute") : null,
        maxViews: null,
        maxDownloads: null,
        protect: false,
        password: "",
        alias: "",
        showOwner: false,
        recipients: [],
        notifyOnDownload: false,
        deleteOnExpiry: false,
      };

  const submit = async (values: Values) => {
    const name = values.name.trim();
    const description = values.description.trim();
    const expiresAt = values.expiresAt === null ? null : values.expiresAt.toISOString();
    const alias = values.alias.trim();
    const notifyOnDownload = smtp && values.notifyOnDownload;
    // Deleting on expiry needs an expiry.
    const deleteFilesOnExpiry = expiresAt !== null && values.deleteOnExpiry;
    if (props.mode === "create") {
      const share = await create.mutateAsync({
        name,
        fileIds: props.items.filter((item) => item.kind === "file").map((item) => item.id),
        folderIds: props.items.filter((item) => item.kind === "folder").map((item) => item.id),
        expiresAt,
        maxViews: values.maxViews,
        maxDownloads: values.maxDownloads,
        showOwner: values.showOwner,
        notifyOnDownload,
        deleteFilesOnExpiry,
        ...(description === "" ? {} : { description }),
        ...(values.protect ? { password: values.password } : {}),
        ...(alias === "" ? {} : { alias }),
        ...(canMail && values.recipients.length > 0 ? { recipients: values.recipients } : {}),
      });
      setCreated(share);
      props.onCreated?.();
      return;
    }
    const { share } = props;
    await update.mutateAsync({
      id: share.id,
      body: {
        name: name === "" ? null : name,
        description: description === "" ? null : description,
        expiresAt,
        maxViews: values.maxViews,
        maxDownloads: values.maxDownloads,
        showOwner: values.showOwner,
        notifyOnDownload,
        deleteFilesOnExpiry,
        ...(alias !== "" && alias.toLowerCase() !== share.alias ? { alias } : {}),
      },
    });
    if (!values.protect && share.passwordProtected) {
      await password.mutateAsync({ id: share.id, password: null });
    } else if (values.protect && values.password !== "") {
      await password.mutateAsync({ id: share.id, password: values.password });
    }
    props.onClose();
  };

  if (created !== null) {
    return (
      <Modal
        open
        centered
        width={460}
        title={<DialogTitle icon={IconLink}>{t("created.title")}</DialogTitle>}
        onCancel={props.onClose}
        footer={
          <Flex justify="end" gap={token.marginXS}>
            <Button onClick={props.onClose}>{t("created.close")}</Button>
            <Button
              type="primary"
              icon={<IconDownload {...ICON} />}
              onClick={() => {
                downloadQr(qrBox.current, created.name ?? created.alias).then(
                  () => {
                    setQrFailed(false);
                  },
                  () => {
                    setQrFailed(true);
                  },
                );
              }}
            >
              {t("created.downloadQr")}
            </Button>
          </Flex>
        }
      >
        <Flex vertical gap={token.margin} data-testid="share-created">
          <Flex justify="center" ref={qrBox}>
            <QRCode
              type="svg"
              value={shareUrl(created.alias)}
              size={240}
              color="#000000"
              bgColor="#ffffff"
              aria-label={t("created.qr")}
            />
          </Flex>
          {qrFailed ? <Alert type="warning" showIcon title={t("created.qrFailed")} /> : null}
          <Typography.Text type="secondary">{t("created.ready")}</Typography.Text>
          <Flex gap={token.marginXS}>
            <Input
              dir="ltr"
              readOnly
              value={shareUrl(created.alias)}
              aria-label={t("form.alias")}
            />
            <CopyLinkButton alias={created.alias} />
          </Flex>
          <Flex gap={token.marginXS} wrap>
            <Tag>
              {created.expiresAt === null
                ? t("expiry.never")
                : t("created.until", { date: formatDateTime(created.expiresAt, i18n.language) })}
            </Tag>
            {created.passwordProtected ? (
              <Tag color="success" icon={<IconLock {...ICON} width={12} height={12} />}>
                {t("security.password")}
              </Tag>
            ) : null}
            {created.maxDownloads === null ? null : (
              <Tag>
                {t("created.downloads", { n: created.maxDownloads, count: created.maxDownloads })}
              </Tag>
            )}
            {created.recipients.length === 0 ? null : (
              <Tag color="processing" icon={<IconMail {...ICON} width={12} height={12} />}>
                {`${t("common:linkMail.titleShare")} · ${String(created.recipients.length)}`}
              </Tag>
            )}
          </Flex>
        </Flex>
      </Modal>
    );
  }

  const recipientCount = watch?.recipients?.length ?? 0;
  const views = watch?.maxViews ?? null;
  const downloads = watch?.maxDownloads ?? null;
  const expiry = watch === undefined ? initial.expiresAt : (watch.expiresAt ?? null);
  const deleteOnExpiry = (watch?.deleteOnExpiry ?? initial.deleteOnExpiry) && expiry !== null;
  const summary = {
    expiry:
      expiry === null
        ? t("summary.never")
        : [
            formatDateTime(expiry.toISOString(), i18n.language),
            deleteOnExpiry ? t("summary.thenDeleted") : null,
          ]
            .filter((part) => part !== null)
            .join(" · "),
    password: protect ? t("summary.on") : t("summary.off"),
    limits:
      views === null && downloads === null
        ? t("summary.unlimited")
        : [
            views === null ? null : `${t("columns.views")}: ${String(views)}`,
            downloads === null ? null : `${t("columns.downloads")}: ${String(downloads)}`,
          ]
            .filter((part) => part !== null)
            .join(" · "),
    recipients:
      recipientCount === 0
        ? t("summary.off")
        : t("common:linkMail.count", { count: recipientCount }),
    notify: smtp && watch?.notifyOnDownload === true ? t("summary.on") : t("summary.off"),
  };

  return (
    <Modal
      open
      title={
        <DialogTitle icon={IconShare}>
          {editing ? t("form.editTitle") : t("form.title")}
        </DialogTitle>
      }
      onCancel={props.onClose}
      width={520}
      centered
      okText={editing ? t("form.save") : t("form.submit")}
      cancelText={t("form.cancel")}
      okButtonProps={{ loading: busy, htmlType: "submit", form: "share-form" }}
      afterOpenChange={focusName}
      styles={{ body: scrollingModalBody(180) }}
      destroyOnHidden
    >
      <Form<Values>
        name="share-form"
        form={form}
        layout="vertical"
        initialValues={initial}
        onFinish={(values) => {
          void submit(values).catch(() => undefined);
        }}
        onFinishFailed={({ errorFields }) => {
          const first = errorFields[0]?.name[0];
          const section: Record<string, string> = {
            expiresAt: "expiry",
            password: "password",
            recipients: "recipients",
            alias: "advanced",
          };
          if (typeof first === "string" && first in section) {
            setOpen(section[first]);
          }
        }}
        style={{ marginTop: token.marginSM }}
      >
        <Form.Item
          name="name"
          label={t("form.name")}
          rules={[{ required: true, whitespace: true, message: t("form.nameRequired") }]}
        >
          <Input ref={nameInput} maxLength={255} autoComplete="off" />
        </Form.Item>

        <Form.Item name="description" label={t("form.description")}>
          {/* Fixed rows, not autoSize: its hidden measuring textarea is styled through an inline style attribute, which the strict CSP blocks, so it showed up on the page. */}
          <Input.TextArea
            maxLength={2000}
            rows={2}
            placeholder={t("form.descriptionPlaceholder")}
          />
        </Form.Item>

        <Collapse
          accordion
          size="small"
          activeKey={open === undefined ? [] : [open]}
          onChange={(keys) => {
            setOpen(keys[0]);
          }}
          items={[
            {
              key: "expiry",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconCalendar {...ICON} />}>{t("form.expiry")}</SectionLabel>
              ),
              extra: <SectionSummary>{summary.expiry}</SectionSummary>,
              children: (
                <Flex vertical gap={token.marginSM}>
                  <Form.Item
                    name="expiresAt"
                    style={{ marginBottom: 0 }}
                    extra={limited ? t("form.maxLifetime", { days: maxDays }) : undefined}
                    rules={[
                      ...(limited ? [{ required: true, message: t("form.expiryRequired") }] : []),
                      {
                        validator: async (_, value: Dayjs | null | undefined) => {
                          await Promise.resolve();
                          if (value?.isBefore(dayjs()) === true) {
                            throw new Error(t("form.expiryPast"));
                          }
                        },
                      },
                    ]}
                  >
                    <DatePicker
                      showTime={{ format: "HH:mm" }}
                      format="L HH:mm"
                      style={{ width: "100%" }}
                      aria-label={t("form.expiry")}
                      placeholder={t("form.expiryPlaceholder")}
                      disabledDate={(day) =>
                        day.isBefore(dayjs(), "day") ||
                        (limited && day.isAfter(dayjs().add(maxDays, "day"), "day"))
                      }
                      onChange={(value: Dayjs | null) => {
                        if (value === null) {
                          form.setFieldValue("deleteOnExpiry", false);
                        }
                      }}
                    />
                  </Form.Item>
                  <Flex vertical gap={token.marginXS}>
                    <Flex align="center" gap={token.marginXS}>
                      <Form.Item name="deleteOnExpiry" valuePropName="checked" noStyle>
                        <Switch disabled={expiry === null} aria-label={t("form.deleteOnExpiry")} />
                      </Form.Item>
                      <Typography.Text>{t("form.deleteOnExpiry")}</Typography.Text>
                    </Flex>
                    <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                      {expiry === null
                        ? t("form.deleteOnExpiryNeedsDate")
                        : t("form.deleteOnExpiryHelp")}
                    </Typography.Text>
                  </Flex>
                </Flex>
              ),
            },
            {
              key: "password",
              forceRender: true,
              label: <SectionLabel icon={<IconLock {...ICON} />}>{t("form.protect")}</SectionLabel>,
              extra: <SectionSummary>{summary.password}</SectionSummary>,
              children: (
                <Flex vertical gap={token.marginSM}>
                  <Flex align="center" gap={token.marginXS}>
                    <Form.Item name="protect" valuePropName="checked" noStyle>
                      <Switch
                        aria-label={t("form.protect")}
                        onChange={(on) => {
                          if (!on) {
                            form.setFieldValue("password", "");
                          }
                        }}
                      />
                    </Form.Item>
                    <Typography.Text>{t("form.protect")}</Typography.Text>
                  </Flex>
                  {protect ? (
                    <Form.Item
                      label={t("form.password")}
                      extra={hadPassword ? t("form.passwordKeep") : t("form.passwordHelp")}
                      required={!hadPassword}
                      style={{ marginBottom: 0 }}
                    >
                      <Flex gap={token.marginXS}>
                        <Form.Item
                          name="password"
                          noStyle
                          rules={[
                            ...(hadPassword
                              ? []
                              : [{ required: true, message: t("form.passwordRequired") }]),
                            {
                              min: minPassword,
                              message: t("form.passwordMin", {
                                n: minPassword,
                                count: minPassword,
                              }),
                            },
                            { max: 256 },
                            {
                              validator: (_rule, value: unknown) =>
                                typeof value !== "string" ||
                                value === "" ||
                                hasLetterAndDigit(value)
                                  ? Promise.resolve()
                                  : Promise.reject(new Error(t("form.passwordMix"))),
                            },
                          ]}
                        >
                          <PasswordInput
                            autoComplete="new-password"
                            aria-label={t("form.password")}
                            placeholder={t("form.password")}
                          />
                        </Form.Item>
                        <Button
                          icon={<IconKey {...ICON} />}
                          onClick={() => {
                            form.setFieldValue(
                              "password",
                              randomPassword(Math.max(14, minPassword)),
                            );
                            void form.validateFields(["password"]);
                          }}
                        >
                          {t("form.generate")}
                        </Button>
                      </Flex>
                    </Form.Item>
                  ) : null}
                </Flex>
              ),
            },
            {
              key: "limits",
              forceRender: true,
              label: <SectionLabel icon={<IconRuler {...ICON} />}>{t("form.limits")}</SectionLabel>,
              extra: <SectionSummary>{summary.limits}</SectionSummary>,
              children: (
                <Flex vertical>
                  <Flex gap={token.margin} wrap>
                    <Form.Item
                      name="maxViews"
                      label={t("form.maxViews")}
                      style={{ flex: "1 1 160px", marginBottom: 0 }}
                    >
                      <InputNumber
                        min={1}
                        precision={0}
                        style={{ width: "100%" }}
                        placeholder={t("form.unlimited")}
                      />
                    </Form.Item>
                    <Form.Item
                      name="maxDownloads"
                      label={t("form.maxDownloads")}
                      style={{ flex: "1 1 160px", marginBottom: 0 }}
                    >
                      <InputNumber
                        min={1}
                        precision={0}
                        style={{ width: "100%" }}
                        placeholder={t("form.unlimited")}
                      />
                    </Form.Item>
                  </Flex>
                  <Typography.Text
                    type="secondary"
                    style={{ fontSize: token.fontSizeSM, marginTop: token.marginXS }}
                  >
                    {t("form.maxDownloadsHelp")}
                  </Typography.Text>
                </Flex>
              ),
            },
            ...(editing
              ? []
              : [
                  {
                    key: "recipients",
                    forceRender: true,
                    label: (
                      <SectionLabel icon={<IconMail {...ICON} />}>
                        {t("form.recipients")}
                      </SectionLabel>
                    ),
                    extra: <SectionSummary>{summary.recipients}</SectionSummary>,
                    children: (
                      <Form.Item
                        name="recipients"
                        extra={recipientsHelp}
                        rules={[
                          emailListRule({
                            invalid: t("common:linkMail.invalid"),
                            tooMany: t("common:linkMail.tooMany", {
                              n: MAX_LINK_RECIPIENTS,
                              count: MAX_LINK_RECIPIENTS,
                            }),
                          }),
                        ]}
                        style={{ marginBottom: 0 }}
                      >
                        <EmailTagsInput
                          ariaLabel={t("form.recipients")}
                          placeholder={t("common:linkMail.placeholder")}
                          disabled={!canMail}
                        />
                      </Form.Item>
                    ),
                  },
                ]),
            {
              key: "notify",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconMail {...ICON} />}>{t("form.notifySection")}</SectionLabel>
              ),
              extra: <SectionSummary>{summary.notify}</SectionSummary>,
              children: (
                <Flex vertical gap={token.marginXS}>
                  <Flex align="center" gap={token.marginXS}>
                    <Form.Item name="notifyOnDownload" valuePropName="checked" noStyle>
                      <Switch disabled={!smtp} aria-label={t("form.notify")} />
                    </Form.Item>
                    <Typography.Text>{t("form.notify")}</Typography.Text>
                  </Flex>
                  <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                    {smtp ? t("form.notifyHelp") : t("form.notifyNoSmtp")}
                  </Typography.Text>
                </Flex>
              ),
            },
            {
              key: "advanced",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconAdjustments {...ICON} />}>
                  {t("form.advanced")}
                </SectionLabel>
              ),
              children: (
                <Flex vertical>
                  <Form.Item
                    name="alias"
                    label={t("form.alias")}
                    extra={editing ? t("form.aliasHelpEdit") : t("form.aliasHelp")}
                    // The server also refuses a leading "--" (it reads like an option).
                    // Starts and ends with a letter or digit, as the server requires of a new alias.
                    rules={[
                      {
                        pattern: /^[A-Za-z0-9][A-Za-z0-9_-]{1,62}[A-Za-z0-9]$/,
                        message: t("form.aliasInvalid"),
                      },
                    ]}
                  >
                    <Input dir="ltr" prefix="/s/" maxLength={64} autoComplete="off" />
                  </Form.Item>
                  <Form.Item name="showOwner" valuePropName="checked" style={{ marginBottom: 0 }}>
                    <Checkbox>{t("form.showOwner")}</Checkbox>
                  </Form.Item>
                </Flex>
              ),
            },
          ]}
        />

        {failure ? (
          <div style={{ marginTop: token.margin }}>
            <ErrorAlert error={failure} />
          </div>
        ) : null}
      </Form>
    </Modal>
  );
}
