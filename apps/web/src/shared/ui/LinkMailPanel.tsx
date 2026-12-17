import { Fragment } from "react";
import { IconMail, IconRefresh, IconSend, IconTrash } from "@tabler/icons-react";
import { Alert, Button, Collapse, Flex, Form, Popconfirm, Tag, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../errors";
import { formatDateTime } from "../format/dateTime";
import { EmailTagsInput, emailListRule, MAX_LINK_RECIPIENTS } from "./EmailTagsInput";
import { SectionLabel, SectionSummary } from "./LinkDetails";
import { UserText } from "./UserText";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

export type LinkMailState = "pending" | "sent" | "failed" | "skipped_no_smtp";

/** One address a link was sent to, the same for share and receive links. */
export interface LinkMailRow {
  id: string;
  email: string;
  lastSentAt: string | null;
  count: number;
  state: LinkMailState | null;
}

const STATE_COLOR: Record<LinkMailState, string> = {
  pending: "processing",
  sent: "success",
  failed: "error",
  skipped_no_smtp: "default",
};

/**
 * The "sent by email" part of a link's details: who got it, when, and a way
 * to add people or send it again. Folded by default, with how many addresses
 * it holds on the header, so the dialog stays short. Never shows or sends the
 * link's password.
 */
export function LinkMailPanel({
  rows,
  smtp,
  enabled,
  passwordProtected,
  title,
  adding,
  resendingId,
  rowError = null,
  error,
  onAdd,
  onResend,
  onRemove,
}: {
  rows: readonly LinkMailRow[];
  smtp: boolean;
  /** The administrator lets users mail their links (the server's `linkMailEnabled`). */
  enabled: boolean;
  passwordProtected: boolean;
  title: string;
  /** True while new addresses are being added and mailed. */
  adding: boolean;
  /** The row whose "send again" request is running. */
  resendingId: string | null;
  /** A failed "send again", shown under the row it was for. */
  rowError?: { id: string; error: unknown } | null;
  error: unknown;
  onAdd: (emails: string[]) => Promise<unknown>;
  onResend: (id: string) => void;
  onRemove: (id: string) => void;
}) {
  const { t, i18n } = useTranslation("common");
  const { token } = theme.useToken();
  const [form] = Form.useForm<{ emails: string[] }>();
  const room = MAX_LINK_RECIPIENTS - rows.length;
  const tooMany = t("linkMail.tooMany", { n: room, count: room });
  const canSend = smtp && enabled;

  const body = (
    <Flex vertical gap={token.marginXS}>
      {enabled ? null : <Alert type="info" showIcon title={t("linkMail.disabled")} />}
      {enabled && !smtp ? <Alert type="info" showIcon title={t("linkMail.noSmtp")} /> : null}
      {canSend && passwordProtected ? (
        <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
          {t("linkMail.passwordNote")}
        </Typography.Text>
      ) : null}

      {canSend && room > 0 ? (
        <Form<{ emails: string[] }>
          form={form}
          initialValues={{ emails: [] }}
          onFinish={({ emails }) => {
            void onAdd(emails)
              .then(() => {
                form.resetFields();
              })
              .catch(() => undefined);
          }}
        >
          <Flex gap={token.marginXS} align="start">
            <Form.Item
              name="emails"
              style={{ flex: 1, marginBottom: 0 }}
              rules={[
                { required: true, type: "array", min: 1, message: t("linkMail.required") },
                emailListRule({
                  invalid: t("linkMail.invalid"),
                  tooMany,
                }),
                {
                  validator: async (_rule: unknown, value: string[] | undefined) => {
                    await Promise.resolve();
                    if ((value?.length ?? 0) > room) {
                      throw new Error(tooMany);
                    }
                  },
                },
              ]}
            >
              <EmailTagsInput
                ariaLabel={t("linkMail.add")}
                placeholder={t("linkMail.placeholder")}
              />
            </Form.Item>
            {/* design-ok: the send button ends the address field's own row, on the right */}
            <Button type="primary" htmlType="submit" loading={adding} icon={<IconSend {...ICON} />}>
              {t("linkMail.send")}
            </Button>
          </Flex>
        </Form>
      ) : null}

      {rows.length === 0 ? (
        <Typography.Text type="secondary">{t("linkMail.empty")}</Typography.Text>
      ) : (
        rows.map((row) => (
          <Fragment key={row.id}>
            <Flex
              align="center"
              gap={token.marginSM}
              wrap
              style={{
                padding: `${String(token.paddingXS)}px 0`,
                borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
              }}
            >
              <Flex vertical style={{ flex: 1, minWidth: 180 }}>
                <Typography.Text ellipsis>
                  <UserText>{row.email}</UserText>
                </Typography.Text>
                <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                  {/* No state and no mail: the address was added while it was still
                    in its cooldown, so nothing was queued for it. */}
                  {row.lastSentAt === null
                    ? row.state === null
                      ? t("linkMail.notSentCooldown")
                      : t("linkMail.notSent")
                    : t("linkMail.sentAt", {
                        date: formatDateTime(row.lastSentAt, i18n.language),
                        count: row.count,
                      })}
                </Typography.Text>
              </Flex>
              {row.state === null ? null : (
                <Tag color={STATE_COLOR[row.state]}>{t(`linkMail.state.${row.state}`)}</Tag>
              )}
              <Button
                size="small"
                icon={<IconRefresh {...ICON} width={14} height={14} />}
                disabled={!canSend}
                loading={resendingId === row.id}
                onClick={() => {
                  onResend(row.id);
                }}
              >
                {t("linkMail.resend")}
              </Button>
              <Popconfirm
                title={t("linkMail.removeConfirm", { email: row.email })}
                okText={t("linkMail.remove")}
                cancelText={t("linkMail.cancel")}
                onConfirm={() => {
                  onRemove(row.id);
                }}
              >
                <Button
                  type="text"
                  size="small"
                  icon={<IconTrash {...ICON} width={14} height={14} />}
                  aria-label={t("linkMail.removeLabel", { email: row.email })}
                  title={t("linkMail.removeLabel", { email: row.email })}
                />
              </Popconfirm>
            </Flex>
            {rowError !== null && rowError.id === row.id ? (
              <ErrorAlert error={rowError.error} />
            ) : null}
          </Fragment>
        ))
      )}
      {error === null || error === undefined ? null : <ErrorAlert error={error} />}
    </Flex>
  );

  return (
    <Collapse
      size="small"
      data-testid="link-mail"
      items={[
        {
          key: "mail",
          label: <SectionLabel icon={<IconMail {...ICON} />}>{title}</SectionLabel>,
          extra: (
            <SectionSummary>
              {rows.length === 0 ? t("linkMail.none") : t("linkMail.count", { count: rows.length })}
            </SectionSummary>
          ),
          children: body,
        },
      ]}
    />
  );
}
