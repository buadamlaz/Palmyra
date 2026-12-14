import { IconDeviceFloppy, IconKey } from "@tabler/icons-react";
import { zodResolver } from "@hookform/resolvers/zod";
import {
  Alert,
  Button,
  Flex,
  Form,
  Input,
  InputNumber,
  Select,
  Switch,
  Tag,
  theme,
  Typography,
} from "antd";
import type { TFunction } from "i18next";
import { useId, useMemo, useState } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { FormActions } from "../../../shared/ui/FormActions";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { FormField } from "../../../shared/ui/FormField";
import { useSmtpTest, useUpdateSmtpSettings } from "../api/mutations";
import {
  SMTP_SECURITY_MODES,
  type SmtpPatch,
  type SmtpSecurity,
  type SmtpSettings,
  type SmtpTestResult,
  type SmtpUnsavedSettings,
} from "../types";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { detailText } from "./feedback";
import { Section } from "./Section";
import { mapSettingsError } from "./settingsErrors";
import { PasswordInput } from "../../../shared/ui/PasswordInput";
import { useSettingsChanges } from "./useSettingsChanges";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

interface SmtpValues {
  enabled: boolean;
  host: string;
  port: number | null;
  security: SmtpSecurity;
  username: string;
  noAuth: boolean;
  password: string;
  clearPassword: boolean;
  fromName: string;
  fromEmail: string;
  allowSelfSignedCertificate: boolean;
}

type SmtpField = keyof SmtpValues;

const SETTING_KEYS: readonly string[] = [
  "enabled",
  "host",
  "port",
  "security",
  "username",
  "noAuth",
  "password",
  "fromName",
  "fromEmail",
  "allowSelfSignedCertificate",
];

/** Protocol names, shown as they are in every language; "none" is translated. */
const SECURITY_LABELS: Readonly<Record<Exclude<SmtpSecurity, "none">, string>> = {
  starttls: "STARTTLS",
  implicit: "SSL/TLS",
};

const STAGE_NAMES = ["connect", "starttls", "auth", "send"] as const;

function valuesOf(settings: SmtpSettings): SmtpValues {
  return {
    enabled: settings.enabled,
    host: settings.host ?? "",
    port: settings.port,
    security: settings.security,
    username: settings.username ?? "",
    noAuth: settings.noAuth,
    password: "",
    clearPassword: false,
    fromName: settings.fromName ?? "",
    fromEmail: settings.fromEmail ?? "",
    allowSelfSignedCertificate: settings.allowSelfSignedCertificate,
  };
}

function textOrNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export function smtpPatchOf(current: SmtpSettings, values: SmtpValues): SmtpPatch {
  const patch: SmtpPatch = {};
  if (values.enabled !== current.enabled) {
    patch.enabled = values.enabled;
  }
  const host = textOrNull(values.host);
  if (host !== current.host) {
    patch.host = host;
  }
  if (values.port !== null && values.port !== current.port) {
    patch.port = values.port;
  }
  if (values.security !== current.security) {
    patch.security = values.security;
  }
  const username = textOrNull(values.username);
  if (username !== current.username) {
    patch.username = username;
  }
  if (values.noAuth !== current.noAuth) {
    patch.noAuth = values.noAuth;
  }
  const fromName = textOrNull(values.fromName);
  if (fromName !== current.fromName) {
    patch.fromName = fromName;
  }
  const fromEmail = textOrNull(values.fromEmail);
  if (fromEmail !== current.fromEmail) {
    patch.fromEmail = fromEmail;
  }
  if (values.allowSelfSignedCertificate !== current.allowSelfSignedCertificate) {
    patch.allowSelfSignedCertificate = values.allowSelfSignedCertificate;
  }
  if (values.password !== "") {
    patch.password = values.password;
  } else if (values.clearPassword) {
    patch.password = null;
  }
  return patch;
}

export function unsavedSmtpOf(values: SmtpValues): SmtpUnsavedSettings | null {
  const host = textOrNull(values.host);
  const fromEmail = textOrNull(values.fromEmail);
  if (host === null || fromEmail === null || values.port === null) {
    return null;
  }
  const username = textOrNull(values.username);
  const fromName = textOrNull(values.fromName);
  return {
    host,
    port: values.port,
    security: values.security,
    fromEmail,
    allowSelfSignedCertificate: values.allowSelfSignedCertificate,
    noAuth: values.noAuth,
    ...(fromName === null ? {} : { fromName }),
    ...(username === null || values.noAuth ? {} : { username }),
    ...(values.password === "" || values.noAuth ? {} : { password: values.password }),
  };
}

const EMAIL_SHAPE = z.email();

/**
 * Switched off, the form saves as it is: nothing below the switch is needed.
 * Switched on, the server must be reachable and the sender known.
 */
function smtpSchema(t: TFunction<"admin">) {
  return z
    .object({
      enabled: z.boolean(),
      host: z.string(),
      port: z.number().nullable(),
      security: z.enum(SMTP_SECURITY_MODES),
      username: z.string(),
      noAuth: z.boolean(),
      password: z.string(),
      clearPassword: z.boolean(),
      fromName: z.string(),
      fromEmail: z.string(),
      allowSelfSignedCertificate: z.boolean(),
    })
    .superRefine((values, context) => {
      if (values.port !== null && !Number.isInteger(values.port)) {
        context.addIssue({ code: "custom", path: ["port"], message: t("validation.integer") });
      }
      const fromEmail = values.fromEmail.trim();
      if (fromEmail !== "" && !EMAIL_SHAPE.safeParse(fromEmail).success) {
        context.addIssue({ code: "custom", path: ["fromEmail"], message: t("validation.email") });
      }
      if (!values.enabled) {
        return;
      }
      for (const field of ["host", "fromEmail"] as const) {
        if (values[field].trim() === "") {
          context.addIssue({ code: "custom", path: [field], message: t("validation.required") });
        }
      }
      if (values.port === null) {
        context.addIssue({ code: "custom", path: ["port"], message: t("validation.required") });
      }
    });
}

type Outcome =
  | { kind: "result"; mode: "saved" | "unsaved"; result: SmtpTestResult }
  | { kind: "failure"; mode: "saved" | "unsaved"; error: unknown };

export function SmtpWorkspace({ settings }: { settings: SmtpSettings }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: string) => `${idPrefix}-${field}`;
  const feedback = useActionFeedback<"saved">();
  const update = useUpdateSmtpSettings();
  const test = useSmtpTest();
  const schema = useMemo(() => smtpSchema(t), [t]);
  const [confirmingClear, setConfirmingClear] = useState(false);
  const [recipient, setRecipient] = useState("");
  const [recipientError, setRecipientError] = useState<string | null>(null);
  const recipientId = id("recipient");
  const recipientHelpId = recipientId + "-help";
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    setFocus,
    setValue,
    getValues,
    formState: { errors, isDirty },
  } = useForm<SmtpValues>({ resolver: zodResolver(schema), defaultValues: valuesOf(settings) });
  const enabled = useWatch({ control, name: "enabled" });
  const noAuth = useWatch({ control, name: "noAuth" });
  const security = useWatch({ control, name: "security" });
  const clearPassword = useWatch({ control, name: "clearPassword" });
  const typedPassword = useWatch({ control, name: "password" }) !== "";

  const changed = useSettingsChanges(control, isDirty, schema, (values) =>
    smtpPatchOf(settings, values),
  );

  function submit(values: SmtpValues) {
    if (update.isPending) {
      return;
    }
    const patch = smtpPatchOf(settings, values);
    if (Object.keys(patch).length === 0) {
      return;
    }
    feedback.clear();
    update.mutate(patch, {
      onSuccess: (saved) => {
        reset(valuesOf(saved));
        feedback.succeed("saved");
      },
      onError: (error) => {
        const failure = mapSettingsError(error, t, SETTING_KEYS);
        if (failure === null) {
          return;
        }
        if (failure.kind === "general") {
          feedback.fail(failure.error);
          return;
        }
        const field = failure.key as SmtpField;
        setError(field, { type: "server", message: failure.message });
        setFocus(field);
      },
    });
  }

  function runTest(mode: "saved" | "unsaved") {
    if (test.isPending) {
      return;
    }
    const to = recipient.trim();
    if (to === "") {
      setRecipientError(t("validation.required"));
      return;
    }
    setRecipientError(null);
    let body;
    if (mode === "saved") {
      body = { to };
    } else {
      const unsaved = unsavedSmtpOf(getValues());
      if (unsaved === null) {
        setRecipientError(t("smtp.test.unsavedIncomplete"));
        return;
      }
      body = { to, useUnsavedSettings: unsaved };
    }
    setOutcome(null);
    test.mutate(body, {
      onSuccess: (result) => {
        setOutcome({ kind: "result", mode, result });
      },
      onError: (error) => {
        if (error instanceof ApiError && error.code === "AUTH_RECENT_AUTH_REQUIRED") {
          return;
        }
        setOutcome({ kind: "failure", mode, error });
      },
    });
  }

  const pending = update.isPending;
  const locked = pending;

  const groupHeading = (key: "auth" | "sender") => (
    <Flex vertical gap={2} style={{ marginTop: token.marginXS, marginBottom: token.marginSM }}>
      <Typography.Text strong>{t(`smtp.groups.${key}`)}</Typography.Text>
      <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
        {t(`smtp.groups.${key}Hint`)}
      </Typography.Text>
    </Flex>
  );

  const flag = (name: "noAuth" | "allowSelfSignedCertificate", label: string, hint?: string) => (
    <Controller
      name={name}
      control={control}
      render={({ field }) => (
        <Flex vertical gap={2} style={{ marginBottom: token.marginSM }}>
          <Flex align="center" gap={token.marginXS}>
            <Switch
              id={id(name)}
              checked={field.value}
              onChange={field.onChange}
              disabled={locked}
            />
            <label htmlFor={id(name)}>{label}</label>
          </Flex>
          {hint === undefined ? null : (
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {hint}
            </Typography.Text>
          )}
        </Flex>
      )}
    />
  );

  return (
    <Flex vertical gap={token.margin}>
      <Section title={t("smtp.pageTitle")} testId="smtp-settings">
        <form
          noValidate
          aria-busy={pending}
          onSubmit={(event) => {
            void handleSubmit(submit)(event);
          }}
        >
          <Form layout="vertical" component={false} requiredMark={false} disabled={locked}>
            <Flex vertical gap={token.marginXXS}>
              <FeedbackAlerts feedback={feedback} />
              <Controller
                name="enabled"
                control={control}
                render={({ field }) => (
                  <Flex
                    vertical
                    gap={2}
                    data-testid="smtp-master-switch"
                    style={{ marginBottom: token.marginSM }}
                  >
                    <Flex align="center" gap={token.marginXS}>
                      <Switch
                        id={id("enabled")}
                        checked={field.value}
                        onChange={field.onChange}
                        disabled={pending}
                      />
                      <label htmlFor={id("enabled")}>{t("smtp.fields.enabled")}</label>
                    </Flex>
                    <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                      {t("smtp.fields.enabledHint")}
                    </Typography.Text>
                  </Flex>
                )}
              />
              {/* Switched off, nothing below the switch is needed: the fields appear when it is on. */}
              {enabled ? (
                <>
                  <Flex gap={token.marginSM} wrap>
                    <div style={{ flex: "2 1 260px" }}>
                      <FormField
                        id={id("host")}
                        label={t("smtp.fields.host")}
                        error={errors.host?.message}
                        extra={t("smtp.fields.hostHint")}
                      >
                        {(control_) => (
                          <Controller
                            name="host"
                            control={control}
                            render={({ field }) => (
                              <Input
                                dir="ltr"
                                {...field}
                                {...control_}
                                autoComplete="off"
                                spellCheck={false}
                              />
                            )}
                          />
                        )}
                      </FormField>
                    </div>
                    <div style={{ flex: "1 1 120px" }}>
                      <FormField
                        id={id("port")}
                        label={t("smtp.fields.port")}
                        error={errors.port?.message}
                      >
                        {(control_) => (
                          <Controller
                            name="port"
                            control={control}
                            render={({ field }) => (
                              <InputNumber
                                {...control_}
                                precision={0}
                                value={field.value}
                                onChange={field.onChange}
                                style={{ width: "100%" }}
                              />
                            )}
                          />
                        )}
                      </FormField>
                    </div>
                    <div style={{ flex: "1 1 180px" }}>
                      <FormField
                        id={id("security")}
                        label={t("smtp.fields.security")}
                        error={errors.security?.message}
                      >
                        {(control_) => (
                          <Controller
                            name="security"
                            control={control}
                            render={({ field }) => (
                              <Select<SmtpSecurity>
                                {...control_}
                                value={field.value}
                                onChange={field.onChange}
                                options={SMTP_SECURITY_MODES.map((mode) => ({
                                  value: mode,
                                  label:
                                    mode === "none"
                                      ? t("smtp.fields.securityNone")
                                      : SECURITY_LABELS[mode],
                                }))}
                              />
                            )}
                          />
                        )}
                      </FormField>
                    </div>
                  </Flex>
                  {/* Certificates only matter once the connection is encrypted. */}
                  {security === "none"
                    ? null
                    : flag(
                        "allowSelfSignedCertificate",
                        t("smtp.fields.allowSelfSigned"),
                        t("smtp.fields.allowSelfSignedHint"),
                      )}
                  {groupHeading("auth")}
                  {flag("noAuth", t("smtp.fields.noAuth"))}
                  <Flex gap={token.marginSM} wrap>
                    <div style={{ flex: "1 1 240px" }}>
                      <FormField
                        id={id("username")}
                        label={t("smtp.fields.username")}
                        error={errors.username?.message}
                      >
                        {(control_) => (
                          <Controller
                            name="username"
                            control={control}
                            render={({ field }) => (
                              <Input
                                dir="ltr"
                                {...field}
                                {...control_}
                                disabled={noAuth || locked}
                                autoComplete="off"
                              />
                            )}
                          />
                        )}
                      </FormField>
                    </div>
                    <div style={{ flex: "1 1 240px" }}>
                      <FormField
                        id={id("password")}
                        label={t("smtp.fields.password")}
                        error={errors.password?.message}
                      >
                        {(control_) => (
                          <Controller
                            name="password"
                            control={control}
                            render={({ field }) => (
                              <PasswordInput
                                {...field}
                                {...control_}
                                disabled={noAuth || locked}
                                autoComplete="new-password"
                                placeholder={t("smtp.fields.passwordPlaceholder")}
                                onChange={(event) => {
                                  field.onChange(event);
                                  if (event.target.value !== "") {
                                    setValue("clearPassword", false, { shouldDirty: true });
                                  }
                                }}
                              />
                            )}
                          />
                        )}
                      </FormField>
                      <Flex
                        align="center"
                        gap={token.marginXS}
                        wrap
                        style={{ marginBottom: token.marginSM }}
                      >
                        {settings.passwordConfigured ? (
                          <Tag
                            color={clearPassword ? "warning" : "success"}
                            variant="filled"
                            style={{ marginInlineEnd: 0 }}
                            data-testid="smtp-password-state"
                          >
                            {t(
                              clearPassword
                                ? "smtp.password.willClear"
                                : typedPassword
                                  ? "smtp.password.willReplace"
                                  : "smtp.password.configured",
                            )}
                          </Tag>
                        ) : (
                          <Tag
                            variant="filled"
                            style={{ marginInlineEnd: 0 }}
                            data-testid="smtp-password-state"
                          >
                            {t("smtp.password.notConfigured")}
                          </Tag>
                        )}
                        {settings.passwordConfigured && !clearPassword ? (
                          <Button
                            type="link"
                            size="small"
                            danger
                            disabled={locked}
                            onClick={() => {
                              setConfirmingClear(true);
                            }}
                          >
                            {t("smtp.password.clear")}
                          </Button>
                        ) : null}
                        {clearPassword ? (
                          <Button
                            type="link"
                            size="small"
                            disabled={locked}
                            onClick={() => {
                              setValue("clearPassword", false, { shouldDirty: true });
                            }}
                          >
                            {t("smtp.password.undoClear")}
                          </Button>
                        ) : null}
                      </Flex>
                    </div>
                  </Flex>
                  {groupHeading("sender")}
                  <Flex gap={token.marginSM} wrap>
                    <div style={{ flex: "1 1 240px" }}>
                      <FormField
                        id={id("fromName")}
                        label={t("smtp.fields.fromName")}
                        error={errors.fromName?.message}
                      >
                        {(control_) => (
                          <Controller
                            name="fromName"
                            control={control}
                            render={({ field }) => <Input {...field} {...control_} />}
                          />
                        )}
                      </FormField>
                    </div>
                    <div style={{ flex: "1 1 240px" }}>
                      <FormField
                        id={id("fromEmail")}
                        label={t("smtp.fields.fromEmail")}
                        error={errors.fromEmail?.message}
                        extra={t("smtp.fields.fromEmailHint")}
                      >
                        {(control_) => (
                          <Controller
                            name="fromEmail"
                            control={control}
                            render={({ field }) => (
                              <Input
                                dir="ltr"
                                {...field}
                                {...control_}
                                type="email"
                                autoComplete="off"
                              />
                            )}
                          />
                        )}
                      </FormField>
                    </div>
                  </Flex>
                </>
              ) : null}
              <div style={{ marginTop: token.marginXS }}>
                <FormActions>
                  <SavedStatus feedback={feedback} dirty={changed} noticeKey="settings.saved" />
                  <Button
                    icon={<IconDeviceFloppy {...ICON} />}
                    type="primary"
                    htmlType="submit"
                    loading={pending}
                    disabled={!changed}
                  >
                    {t("settings.save")}
                  </Button>
                </FormActions>
              </div>
            </Flex>
          </Form>
        </form>
      </Section>
      {enabled ? (
        <Section
          title={t("smtp.test.title")}
          description={t("smtp.test.description")}
          testId="smtp-test"
        >
          <Flex vertical gap={token.marginSM}>
            {/* One row as in Palmr v3: label, address, then both test buttons. */}
            <Flex align="center" gap={token.marginSM} wrap>
              <label htmlFor={recipientId} style={{ flex: "none" }}>
                {t("smtp.test.recipient")}
              </label>
              <Input
                dir="ltr"
                id={recipientId}
                type="email"
                value={recipient}
                autoComplete="off"
                status={recipientError === null ? "" : "error"}
                aria-invalid={recipientError !== null}
                {...(recipientError === null ? {} : { "aria-describedby": recipientHelpId })}
                style={{ flex: "1 1 240px", minWidth: 0 }}
                onChange={(event) => {
                  setRecipient(event.target.value);
                }}
              />
              <Flex gap={token.marginXS} wrap style={{ marginLeft: "auto" }}>
                <Button
                  loading={test.isPending}
                  onClick={() => {
                    runTest("saved");
                  }}
                >
                  {t("smtp.test.saved")}
                </Button>
                <Button
                  loading={test.isPending}
                  onClick={() => {
                    runTest("unsaved");
                  }}
                >
                  {t("smtp.test.unsaved")}
                </Button>
              </Flex>
            </Flex>
            {recipientError === null ? null : (
              <Typography.Text type="danger" id={recipientHelpId}>
                {recipientError}
              </Typography.Text>
            )}
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {t("smtp.test.unsavedHint")}
            </Typography.Text>
            {outcome === null ? null : <TestOutcome outcome={outcome} />}
          </Flex>
        </Section>
      ) : null}
      <ConfirmDialog
        open={confirmingClear}
        title={t("smtp.password.clearDialog.title")}
        icon={IconKey}
        description={
          <Typography.Text>{t("smtp.password.clearDialog.description")}</Typography.Text>
        }
        confirmLabel={t("smtp.password.clearDialog.confirm")}
        danger
        onCancel={() => {
          setConfirmingClear(false);
        }}
        onConfirm={() => {
          setValue("password", "", { shouldDirty: true });
          setValue("clearPassword", true, { shouldDirty: true });
          setConfirmingClear(false);
        }}
      />
    </Flex>
  );
}

function TestOutcome({ outcome }: { outcome: Outcome }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const modeLabel = t(`smtp.test.mode.${outcome.mode}`);
  if (outcome.kind === "failure") {
    const stage = outcome.error instanceof ApiError ? detailText(outcome.error, "stage") : null;
    const known = STAGE_NAMES.find((name) => name === stage);
    return (
      <Flex vertical gap={token.marginXS} data-testid="smtp-test-failure">
        <ErrorAlert error={outcome.error} />
        {known === undefined ? null : (
          <Typography.Text type="secondary">
            {t("smtp.test.failedAt", { stage: t(`smtp.test.stages.${known}`), mode: modeLabel })}
          </Typography.Text>
        )}
      </Flex>
    );
  }
  const { result } = outcome;
  return (
    <Flex vertical gap={token.marginXS} data-testid="smtp-test-result">
      <Alert
        type={result.ok ? "success" : "warning"}
        showIcon
        role="status"
        title={t(result.ok ? "smtp.test.succeeded" : "smtp.test.incomplete", { mode: modeLabel })}
        description={t("smtp.test.duration", { ms: result.durationMs })}
      />
      <ol aria-label={t("smtp.test.stagesLabel")} style={{ margin: 0, paddingInlineStart: 0 }}>
        {result.stages.map((stage) => (
          <li
            key={stage.name}
            data-stage={stage.name}
            data-ok={stage.ok ? "true" : "false"}
            style={{
              listStyle: "none",
              display: "flex",
              gap: token.marginXS,
              alignItems: "center",
            }}
          >
            <Tag
              color={stage.ok ? "success" : "error"}
              variant="filled"
              style={{ marginInlineEnd: 0 }}
            >
              {t(stage.ok ? "smtp.test.stageOk" : "smtp.test.stageFailed")}
            </Tag>
            <Typography.Text>{t(`smtp.test.stages.${stage.name}`)}</Typography.Text>
          </li>
        ))}
      </ol>
    </Flex>
  );
}
