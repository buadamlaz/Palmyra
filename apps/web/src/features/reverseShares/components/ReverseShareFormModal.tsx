import {
  IconCalendar,
  IconDownload,
  IconFileDescription,
  IconInbox,
  IconKey,
  IconLayout,
  IconLink,
  IconLock,
  IconMail,
  IconRuler,
  IconUserCircle,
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
  Radio,
  Select,
  Skeleton,
  Space,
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
import { formatBytes } from "../../../shared/format/bytes";
import { formatDateTime } from "../../../shared/format/dateTime";
import { downloadQr, hasLetterAndDigit, randomPassword } from "../../../shared/ui/links";
import {
  type FieldPolicy,
  type ReverseShare,
  type ReverseShareLayout,
  receiveUrl,
  useCreateReverseShare,
  useLinkPolicy,
  useSetReverseSharePassword,
  useUpdateReverseShare,
} from "../api/api";
import {
  choiceOf,
  extensionsOf,
  fromBytes,
  MAX_EXTENSIONS,
  parseExtensions,
  type SizeUnit,
  toBytes,
  type TypeGroup,
} from "../model";
import { CopyLinkButton } from "./parts";
import { PasswordInput } from "../../../shared/ui/PasswordInput";
import { DialogTitle } from "../../../shared/ui/DialogTitle";
import { scrollingModalBody } from "../../../shared/ui/modalBody";
import { SectionLabel, SectionSummary } from "../../../shared/ui/LinkDetails";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;
const POLICIES: readonly FieldPolicy[] = ["hidden", "optional", "required"];

interface Values {
  name: string;
  description: string;
  layout: ReverseShareLayout;
  expiresAt: Dayjs | null;
  protect: boolean;
  password: string;
  maxFiles: number | null;
  maxFileSize: number | null;
  maxFileSizeUnit: SizeUnit;
  maxTotal: number | null;
  maxTotalUnit: SizeUnit;
  typeGroups: TypeGroup[];
  otherTypes: string;
  nameField: FieldPolicy;
  emailField: FieldPolicy;
  descriptionField: FieldPolicy;
  notifyOwner: boolean;
}

type Props =
  | { mode: "create"; onClose: () => void }
  | { mode: "edit"; link: ReverseShare; onClose: () => void };

/** The receive-link dialog: name and description up front, every option folded away. */
export function ReverseShareFormModal(props: Props) {
  const { t, i18n } = useTranslation("reverseShares");
  const { token } = theme.useToken();
  const qrBox = useRef<HTMLDivElement>(null);
  const [form] = Form.useForm<Values>();
  const policy = useLinkPolicy();
  const create = useCreateReverseShare();
  const update = useUpdateReverseShare();
  const password = useSetReverseSharePassword();
  const editing = props.mode === "edit";
  const hadPassword = editing && props.link.passwordProtected;
  const maxDays = policy.data?.maxPublicLinkLifetimeDays ?? 0;
  const minPassword = Math.max(8, policy.data?.publicLinkPasswordMinLength ?? 8);
  const smtp = policy.data?.smtpConfigured ?? false;
  const limited = maxDays > 0;
  const [open, setOpen] = useState<string | undefined>(undefined);
  const [created, setCreated] = useState<ReverseShare | null>(null);
  const [qrFailed, setQrFailed] = useState(false);
  const nameInput = useRef<InputRef>(null);
  const focusName = useFocusOnOpen(nameInput);
  const failure = create.error ?? update.error ?? password.error;
  const busy = create.isPending || update.isPending || password.isPending;

  const watch = Form.useWatch([], form) as Partial<Values> | undefined;
  const protect = watch?.protect ?? hadPassword;
  const groups = watch?.typeGroups ?? [];

  const initial = ((): Values => {
    if (props.mode === "edit") {
      const { link } = props;
      const size = fromBytes(link.maxFileSizeBytes);
      const total = fromBytes(link.maxTotalBytes);
      const choice = choiceOf(link.allowedExtensions);
      return {
        name: link.name ?? "",
        description: link.description ?? "",
        layout: link.layout,
        expiresAt: link.expiresAt === null ? null : dayjs(link.expiresAt),
        protect: link.passwordProtected,
        password: "",
        maxFiles: link.maxFiles,
        maxFileSize: size.value,
        maxFileSizeUnit: size.value === null ? "mb" : size.unit,
        maxTotal: total.value,
        maxTotalUnit: total.unit,
        typeGroups: choice.groups,
        otherTypes: choice.other,
        nameField: link.nameField,
        emailField: link.emailField,
        descriptionField: link.descriptionField,
        notifyOwner: link.notifyOwner,
      };
    }
    const total = fromBytes(policy.data?.reverseShareDefaultMaxTotalBytes ?? null);
    return {
      name: "",
      description: "",
      layout: "standard",
      expiresAt: limited ? dayjs().add(maxDays, "day").startOf("minute") : null,
      protect: false,
      password: "",
      maxFiles: null,
      maxFileSize: null,
      maxFileSizeUnit: "mb",
      maxTotal: total.value,
      maxTotalUnit: total.unit,
      typeGroups: [],
      otherTypes: "",
      nameField: "optional",
      emailField: "optional",
      descriptionField: "optional",
      notifyOwner: false,
    };
  })();

  const submit = async (values: Values) => {
    const name = values.name.trim();
    const description = values.description.trim();
    const common = {
      name,
      description: description === "" ? null : description,
      layout: values.layout,
      expiresAt: values.expiresAt === null ? null : values.expiresAt.toISOString(),
      maxFiles: values.maxFiles,
      maxFileSizeBytes: toBytes(values.maxFileSize, values.maxFileSizeUnit),
      maxTotalBytes: toBytes(values.maxTotal, values.maxTotalUnit),
      allowedExtensions: extensionsOf({ groups: values.typeGroups, other: values.otherTypes }),
      nameField: values.nameField,
      emailField: values.emailField,
      descriptionField: values.descriptionField,
      notifyOwner: smtp && values.notifyOwner,
    };
    if (props.mode === "create") {
      const link = await create.mutateAsync({
        ...common,
        ...(values.protect ? { password: values.password } : {}),
      });
      setCreated(link);
      return;
    }
    const { link } = props;
    await update.mutateAsync({ id: link.id, body: common });
    if (!values.protect && link.passwordProtected) {
      await password.mutateAsync({ id: link.id, password: null });
    } else if (values.protect && values.password !== "") {
      await password.mutateAsync({ id: link.id, password: values.password });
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
        <Flex vertical gap={token.margin} data-testid="receive-created">
          <Flex justify="center" ref={qrBox}>
            <QRCode
              type="svg"
              value={receiveUrl(created.alias)}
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
              value={receiveUrl(created.alias)}
              aria-label={t("created.title")}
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
            {created.maxTotalBytes === null ? null : (
              <Tag>
                {t("created.total", { size: formatBytes(created.maxTotalBytes, i18n.language) })}
              </Tag>
            )}
          </Flex>
        </Flex>
      </Modal>
    );
  }

  // The defaults (total limit, lifetime) come from the server: wait for them so
  // the form starts with the administrator's values.
  if (policy.data === undefined && !policy.isError) {
    return (
      <Modal
        open
        title={<DialogTitle icon={IconInbox}>{t("form.title")}</DialogTitle>}
        onCancel={props.onClose}
        footer={null}
        centered
      >
        <Skeleton active paragraph={{ rows: 4 }} />
      </Modal>
    );
  }

  const unit = (field: "maxFileSizeUnit" | "maxTotalUnit") => (
    <Form.Item name={field} noStyle>
      <Select<SizeUnit>
        aria-label={t("form.unit")}
        style={{ width: 76 }}
        options={[
          { value: "mb", label: "MiB" },
          { value: "gb", label: "GiB" },
        ]}
      />
    </Form.Item>
  );

  const policySelect = (field: "nameField" | "emailField" | "descriptionField", label: string) => (
    <Form.Item name={field} label={label} style={{ flex: "1 1 140px", marginBottom: 0 }}>
      <Select<FieldPolicy>
        aria-label={label}
        options={POLICIES.map((value) => ({ value, label: t(`policy.${value}`) }))}
      />
    </Form.Item>
  );

  const total = watch?.maxTotal;
  const openAndUnlimited =
    watch !== undefined && !protect && (total === null || total === undefined);

  const summary = {
    layout: t(`layout.${watch?.layout ?? initial.layout}`),
    expiry:
      watch?.expiresAt === null || watch?.expiresAt === undefined
        ? t("summary.never")
        : formatDateTime(watch.expiresAt.toISOString(), i18n.language),
    password: protect ? t("summary.on") : t("summary.off"),
    limits:
      total === null || total === undefined
        ? t("summary.unlimited")
        : formatBytes(toBytes(total, watch?.maxTotalUnit ?? "gb") ?? 0, i18n.language),
    types:
      groups.length === 0 ? t("summary.allTypes") : groups.map((g) => t(`types.${g}`)).join(", "),
    notify: smtp && watch?.notifyOwner === true ? t("summary.on") : t("summary.off"),
  };
  const extra = (text: string) => <SectionSummary>{text}</SectionSummary>;

  return (
    <Modal
      open
      title={
        <DialogTitle icon={IconInbox}>
          {editing ? t("form.editTitle") : t("form.title")}
        </DialogTitle>
      }
      onCancel={props.onClose}
      width={560}
      centered
      okText={editing ? t("form.save") : t("form.submit")}
      cancelText={t("form.cancel")}
      okButtonProps={{ loading: busy, htmlType: "submit", form: "receive-form" }}
      afterOpenChange={focusName}
      styles={{ body: scrollingModalBody(180) }}
      destroyOnHidden
    >
      <Form<Values>
        name="receive-form"
        form={form}
        layout="vertical"
        initialValues={initial}
        onFinish={(values) => {
          void submit(values).catch(() => undefined);
        }}
        onFinishFailed={({ errorFields }) => {
          const first = errorFields[0]?.name[0];
          const section: Record<string, string> = {
            password: "password",
            expiresAt: "expiry",
            otherTypes: "types",
            maxFiles: "limits",
            maxFileSize: "limits",
            maxTotal: "limits",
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
          <Input
            ref={nameInput}
            maxLength={255}
            autoComplete="off"
            placeholder={t("form.namePlaceholder")}
          />
        </Form.Item>

        <Form.Item name="description" label={t("form.description")}>
          <Input
            maxLength={500}
            autoComplete="off"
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
              key: "layout",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconLayout {...ICON} />}>{t("sections.layout")}</SectionLabel>
              ),
              extra: extra(summary.layout),
              children: (
                <Form.Item name="layout" style={{ marginBottom: 0 }}>
                  <Radio.Group style={{ width: "100%" }}>
                    <Flex vertical gap={token.marginXS}>
                      <Radio value="standard">
                        <Flex vertical>
                          <span>{t("layout.standard")}</span>
                          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                            {t("layout.standardHelp")}
                          </Typography.Text>
                        </Flex>
                      </Radio>
                      <Radio value="hero">
                        <Flex vertical>
                          <span>{t("layout.hero")}</span>
                          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                            {t("layout.heroHelp")}
                          </Typography.Text>
                        </Flex>
                      </Radio>
                    </Flex>
                  </Radio.Group>
                </Form.Item>
              ),
            },
            {
              key: "expiry",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconCalendar {...ICON} />}>
                  {t("sections.expiry")}
                </SectionLabel>
              ),
              extra: extra(summary.expiry),
              children: (
                <Form.Item
                  name="expiresAt"
                  style={{ marginBottom: 0 }}
                  extra={limited ? t("form.maxLifetime", { days: maxDays }) : t("form.expiryHelp")}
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
                    aria-label={t("sections.expiry")}
                    placeholder={t("form.expiryPlaceholder")}
                    disabledDate={(day) =>
                      day.isBefore(dayjs(), "day") ||
                      (limited && day.isAfter(dayjs().add(maxDays, "day"), "day"))
                    }
                  />
                </Form.Item>
              ),
            },
            {
              key: "password",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconLock {...ICON} />}>{t("sections.password")}</SectionLabel>
              ),
              extra: extra(summary.password),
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
              label: (
                <SectionLabel icon={<IconRuler {...ICON} />}>{t("sections.limits")}</SectionLabel>
              ),
              extra: extra(summary.limits),
              children: (
                <Flex vertical>
                  <Form.Item name="maxFiles" label={t("form.maxFiles")}>
                    <InputNumber
                      min={1}
                      max={100000}
                      precision={0}
                      style={{ width: "100%" }}
                      placeholder={t("form.unlimited")}
                    />
                  </Form.Item>
                  <Form.Item label={t("form.maxFileSize")}>
                    <Space.Compact style={{ width: "100%" }}>
                      <Form.Item name="maxFileSize" noStyle>
                        <InputNumber
                          min={1}
                          max={1024 * 1024}
                          precision={0}
                          style={{ width: "100%" }}
                          aria-label={t("form.maxFileSize")}
                          placeholder={t("form.unlimited")}
                        />
                      </Form.Item>
                      {unit("maxFileSizeUnit")}
                    </Space.Compact>
                  </Form.Item>
                  <Form.Item
                    label={t("form.maxTotal")}
                    extra={t("form.maxTotalHelp")}
                    style={{ marginBottom: 0 }}
                  >
                    <Space.Compact style={{ width: "100%" }}>
                      <Form.Item name="maxTotal" noStyle>
                        <InputNumber
                          min={1}
                          max={1024 * 1024}
                          precision={0}
                          style={{ width: "100%" }}
                          aria-label={t("form.maxTotal")}
                          placeholder={t("form.unlimited")}
                        />
                      </Form.Item>
                      {unit("maxTotalUnit")}
                    </Space.Compact>
                  </Form.Item>
                </Flex>
              ),
            },
            {
              key: "types",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconFileDescription {...ICON} />}>
                  {t("sections.types")}
                </SectionLabel>
              ),
              extra: extra(summary.types),
              children: (
                <Flex vertical gap={token.marginSM}>
                  <Typography.Text type="secondary">{t("types.help")}</Typography.Text>
                  <Form.Item name="typeGroups" noStyle>
                    <Checkbox.Group style={{ width: "100%" }}>
                      <Flex vertical gap={token.marginXS}>
                        <Checkbox value="document">
                          {t("types.document")}
                          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                            {` · ${t("types.documentHelp")}`}
                          </Typography.Text>
                        </Checkbox>
                        <Checkbox value="media">
                          {t("types.media")}
                          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                            {` · ${t("types.mediaHelp")}`}
                          </Typography.Text>
                        </Checkbox>
                        <Checkbox value="other">{t("types.other")}</Checkbox>
                      </Flex>
                    </Checkbox.Group>
                  </Form.Item>
                  <Form.Item
                    name="otherTypes"
                    hidden={!groups.includes("other")}
                    extra={t("types.otherHelp")}
                    style={{ marginBottom: 0 }}
                    rules={[
                      {
                        validator: async (_, value: string | undefined) => {
                          await Promise.resolve();
                          const current = form.getFieldValue("typeGroups") as TypeGroup[];
                          if (!current.includes("other")) {
                            return;
                          }
                          const parsed = parseExtensions(value ?? "");
                          if (parsed.length === 0) {
                            throw new Error(t("types.otherRequired"));
                          }
                          if (parsed.some((ext) => !/^[a-z0-9]{1,16}$/.test(ext))) {
                            throw new Error(t("types.otherInvalid"));
                          }
                          const all = extensionsOf({ groups: current, other: value ?? "" });
                          if (all !== null && all.length > MAX_EXTENSIONS) {
                            throw new Error(
                              t("types.tooMany", { n: MAX_EXTENSIONS, count: MAX_EXTENSIONS }),
                            );
                          }
                        },
                      },
                    ]}
                  >
                    <Input
                      aria-label={t("types.other")}
                      placeholder={t("types.otherPlaceholder")}
                      autoComplete="off"
                    />
                  </Form.Item>
                </Flex>
              ),
            },
            {
              key: "fields",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconUserCircle {...ICON} />}>
                  {t("sections.fields")}
                </SectionLabel>
              ),
              children: (
                <Flex vertical gap={token.marginSM}>
                  <Typography.Text type="secondary">{t("fields.help")}</Typography.Text>
                  <Flex gap={token.marginSM} wrap>
                    {policySelect("nameField", t("fields.name"))}
                    {policySelect("emailField", t("fields.email"))}
                    {policySelect("descriptionField", t("fields.note"))}
                  </Flex>
                </Flex>
              ),
            },
            {
              key: "notify",
              forceRender: true,
              label: (
                <SectionLabel icon={<IconMail {...ICON} />}>{t("sections.notify")}</SectionLabel>
              ),
              extra: extra(summary.notify),
              children: (
                <Flex vertical gap={token.marginXS}>
                  <Flex align="center" gap={token.marginXS}>
                    <Form.Item name="notifyOwner" valuePropName="checked" noStyle>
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
          ]}
        />

        {openAndUnlimited ? (
          <Alert
            type="warning"
            showIcon
            style={{ marginTop: token.margin }}
            title={t("form.openWarning")}
          />
        ) : null}

        {failure ? (
          <div style={{ marginTop: token.margin }}>
            <ErrorAlert error={failure} />
          </div>
        ) : null}
      </Form>
    </Modal>
  );
}
