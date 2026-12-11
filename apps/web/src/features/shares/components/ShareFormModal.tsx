import { IconLink, IconLock } from "@tabler/icons-react";
import {
  Alert,
  Button,
  Checkbox,
  Flex,
  Form,
  Input,
  InputNumber,
  Modal,
  Tag,
  theme,
  Typography,
} from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import {
  type ShareDetail,
  shareUrl,
  useCreateShare,
  useLinkPolicy,
  useSetSharePassword,
  useUpdateShare,
} from "../api/api";
import {
  allowedPresets,
  CopyLinkButton,
  ExpiryPicker,
  type ExpiryPreset,
  expiryFor,
  randomPassword,
} from "./parts";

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
  password: string;
  maxViews: number | null;
  maxDownloads: number | null;
  description: string;
  alias: string;
  showOwner: boolean;
}

type Props =
  | { mode: "create"; items: readonly ShareableItem[]; onClose: () => void }
  | { mode: "edit"; share: ShareDetail; onClose: () => void };

/** The share dialog of the design package, for a new share or an existing one. */
export function ShareFormModal(props: Props) {
  const { t, i18n } = useTranslation("shares");
  const { token } = theme.useToken();
  const [form] = Form.useForm<Values>();
  const policy = useLinkPolicy();
  const create = useCreateShare();
  const update = useUpdateShare();
  const password = useSetSharePassword();
  const editing = props.mode === "edit";
  const maxDays = policy.data?.maxPublicLinkLifetimeDays;
  const minPassword = Math.max(8, policy.data?.publicLinkPasswordMinLength ?? 8);
  const [expiry, setExpiry] = useState<ExpiryPreset | "keep">(() =>
    editing ? "keep" : allowedPresets(maxDays).includes("d7") ? "d7" : "d1",
  );
  const [changePassword, setChangePassword] = useState(!editing);
  const [created, setCreated] = useState<ShareDetail | null>(null);
  const failure = create.error ?? update.error ?? password.error;
  const busy = create.isPending || update.isPending || password.isPending;

  const initial: Values = editing
    ? {
        name: props.share.name ?? "",
        password: "",
        maxViews: props.share.maxViews,
        maxDownloads: props.share.maxDownloads,
        description: props.share.description ?? "",
        alias: props.share.alias,
        showOwner: props.share.showOwner,
      }
    : {
        name: props.items.length === 1 ? (props.items[0]?.name ?? "") : "",
        password: "",
        maxViews: null,
        maxDownloads: null,
        description: "",
        alias: "",
        showOwner: false,
      };

  const submit = async (values: Values) => {
    const name = values.name.trim();
    const description = values.description.trim();
    const secret = values.password;
    if (props.mode === "create") {
      const share = await create.mutateAsync({
        name,
        fileIds: props.items.filter((item) => item.kind === "file").map((item) => item.id),
        folderIds: props.items.filter((item) => item.kind === "folder").map((item) => item.id),
        expiresAt: expiry === "keep" ? null : expiryFor(expiry),
        maxViews: values.maxViews,
        maxDownloads: values.maxDownloads,
        showOwner: values.showOwner,
        ...(description === "" ? {} : { description }),
        ...(secret === "" ? {} : { password: secret }),
        ...(values.alias.trim() === "" ? {} : { alias: values.alias.trim() }),
      });
      setCreated(share);
      return;
    }
    const { share } = props;
    await update.mutateAsync({
      id: share.id,
      body: {
        name: name === "" ? null : name,
        description: description === "" ? null : description,
        maxViews: values.maxViews,
        maxDownloads: values.maxDownloads,
        showOwner: values.showOwner,
        ...(expiry === "keep" ? {} : { expiresAt: expiryFor(expiry) }),
        ...(values.alias.trim() !== "" && values.alias.trim().toLowerCase() !== share.alias
          ? { alias: values.alias.trim() }
          : {}),
      },
    });
    if (changePassword && secret !== "") {
      await password.mutateAsync({ id: share.id, password: secret });
    }
    props.onClose();
  };

  if (created !== null) {
    return (
      <Modal
        open
        title={t("created.title")}
        onCancel={props.onClose}
        footer={
          <Button type="primary" onClick={props.onClose}>
            {t("created.done")}
          </Button>
        }
      >
        <Flex vertical gap={token.margin} data-testid="share-created">
          <Flex gap={token.marginXS}>
            <Input
              readOnly
              value={shareUrl(created.alias)}
              prefix={<IconLink {...ICON} />}
              aria-label={t("form.alias")}
            />
            <CopyLinkButton alias={created.alias} label />
          </Flex>
          <Flex gap={token.marginXS} wrap>
            <Tag>
              {created.expiresAt === null
                ? t("expiry.never")
                : t(`form.presets.${expiry === "keep" ? "never" : expiry}`)}
            </Tag>
            {created.passwordProtected ? (
              <Tag color="success" icon={<IconLock {...ICON} width={12} height={12} />}>
                {t("security.password")}
              </Tag>
            ) : null}
            {created.maxDownloads === null ? null : (
              <Tag>{t("created.downloads", { n: created.maxDownloads })}</Tag>
            )}
          </Flex>
          <Alert type="info" showIcon title={t("notice.publicPending")} />
        </Flex>
      </Modal>
    );
  }

  const totalBytes =
    props.mode === "create" ? props.items.reduce((sum, item) => sum + item.sizeBytes, 0) : 0;

  return (
    <Modal
      open
      title={editing ? t("form.editTitle") : t("form.title")}
      onCancel={props.onClose}
      width={560}
      okText={editing ? t("form.save") : t("form.submit")}
      cancelText={t("form.cancel")}
      okButtonProps={{ loading: busy, htmlType: "submit", form: "share-form" }}
      destroyOnHidden
    >
      <Form<Values>
        name="share-form"
        form={form}
        layout="vertical"
        requiredMark={(label, { required }) =>
          required ? (
            <>
              {label}
              <span aria-hidden="true" style={{ color: token.colorError, marginInlineStart: 4 }}>
                *
              </span>
            </>
          ) : label === t("form.expiry") ? (
            label
          ) : (
            <>
              {label}
              <Typography.Text type="secondary" style={{ marginInlineStart: 4, fontWeight: 400 }}>
                {t("form.optional")}
              </Typography.Text>
            </>
          )
        }
        initialValues={initial}
        onFinish={(values) => {
          void submit(values).catch(() => undefined);
        }}
        style={{ marginTop: token.margin }}
      >
        <Form.Item
          name="name"
          label={t("form.name")}
          rules={[{ required: true, whitespace: true, message: t("form.nameRequired") }]}
        >
          <Input maxLength={255} />
        </Form.Item>

        {props.mode === "create" ? (
          <Flex
            align="center"
            gap={token.marginXS}
            style={{
              marginBottom: token.marginLG,
              padding: `${String(token.paddingXS)}px ${String(token.paddingSM)}px`,
              borderRadius: token.borderRadius,
              background: token.colorFillQuaternary,
            }}
          >
            <Typography.Text strong>
              {t("form.selected", { n: props.items.length })}
            </Typography.Text>
            <Typography.Text type="secondary">
              {`· ${formatBytes(totalBytes, i18n.language)}`}
            </Typography.Text>
          </Flex>
        ) : null}

        <Form.Item label={t("form.expiry")}>
          <ExpiryPicker
            value={expiry}
            onChange={setExpiry}
            maxDays={maxDays}
            {...(editing ? { extra: t("form.presets.keep") } : {})}
          />
          {maxDays != null && maxDays > 0 ? (
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {t("form.maxLifetime", { days: maxDays })}
            </Typography.Text>
          ) : null}
        </Form.Item>

        {editing && !changePassword ? (
          <Form.Item label={t("form.password")}>
            <Flex gap={token.marginXS} align="center" wrap>
              <Typography.Text>
                {props.share.passwordProtected ? t("form.passwordSet") : t("form.passwordNone")}
              </Typography.Text>
              <Button
                size="small"
                onClick={() => {
                  setChangePassword(true);
                }}
              >
                {props.share.passwordProtected ? t("form.passwordChange") : t("form.passwordAdd")}
              </Button>
              {props.share.passwordProtected ? (
                <Button
                  size="small"
                  danger
                  loading={password.isPending}
                  onClick={() => {
                    password.mutate({ id: props.share.id, password: null });
                  }}
                >
                  {t("form.passwordRemove")}
                </Button>
              ) : null}
            </Flex>
          </Form.Item>
        ) : (
          <Form.Item label={t("form.password")} extra={t("form.passwordHelp")}>
            <Flex gap={token.marginXS}>
              <Form.Item
                name="password"
                noStyle
                rules={[
                  {
                    min: minPassword,
                    message: t("form.passwordMin", { n: minPassword }),
                  },
                  { max: 256 },
                ]}
              >
                <Input.Password autoComplete="new-password" aria-label={t("form.password")} />
              </Form.Item>
              <Button
                onClick={() => {
                  form.setFieldValue("password", randomPassword());
                  void form.validateFields(["password"]);
                }}
              >
                {t("form.generate")}
              </Button>
            </Flex>
          </Form.Item>
        )}

        <Flex gap={token.margin}>
          <Form.Item
            name="maxViews"
            label={t("form.maxViews")}
            style={{ flex: 1 }}
            rules={[{ type: "number", min: 1, message: t("form.limitMin") }]}
          >
            <InputNumber min={1} precision={0} style={{ width: "100%" }} />
          </Form.Item>
          <Form.Item
            name="maxDownloads"
            label={t("form.maxDownloads")}
            style={{ flex: 1 }}
            rules={[{ type: "number", min: 1, message: t("form.limitMin") }]}
          >
            <InputNumber min={1} precision={0} style={{ width: "100%" }} />
          </Form.Item>
        </Flex>
        <Typography.Text
          type="secondary"
          style={{ display: "block", marginTop: -token.marginSM, marginBottom: token.margin }}
        >
          {t("form.limitsHelp")}
        </Typography.Text>

        <Form.Item
          name="alias"
          label={t("form.alias")}
          extra={editing ? t("form.aliasHelpEdit") : t("form.aliasHelp")}
          rules={[{ pattern: /^[A-Za-z0-9_-]{3,64}$/, message: t("form.aliasInvalid") }]}
        >
          <Input prefix="/s/" maxLength={64} />
        </Form.Item>

        <Form.Item name="description" label={t("form.description")}>
          <Input.TextArea maxLength={2000} autoSize={{ minRows: 2, maxRows: 5 }} />
        </Form.Item>

        <Form.Item name="showOwner" valuePropName="checked" style={{ marginBottom: 0 }}>
          <Checkbox>{t("form.showOwner")}</Checkbox>
        </Form.Item>

        {failure ? (
          <div style={{ marginTop: token.margin }}>
            <ErrorAlert error={failure} />
          </div>
        ) : null}
      </Form>
    </Modal>
  );
}
