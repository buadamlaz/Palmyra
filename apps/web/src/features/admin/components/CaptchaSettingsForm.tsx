import { IconDeviceFloppy } from "@tabler/icons-react";
import { zodResolver } from "@hookform/resolvers/zod";
import { Button, Divider, Flex, Form, Input, Select, Switch, Tag, theme, Typography } from "antd";
import type { TFunction } from "i18next";
import { useId, useMemo, useState } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { CaptchaWidget } from "../../../shared/captcha/CaptchaWidget";
import { FormActions } from "../../../shared/ui/FormActions";
import { FormField } from "../../../shared/ui/FormField";
import { PasswordInput } from "../../../shared/ui/PasswordInput";
import { useCheckCaptcha, useUpdateCaptchaSettings } from "../api/mutations";
import type { CaptchaChoice, CaptchaPatch, CaptchaSettings } from "../types";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { changedKeys, mapSettingsError } from "./settingsErrors";
import { useSettingsChanges } from "./useSettingsChanges";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

const CHOICES = ["off", "turnstile", "recaptcha"] as const satisfies readonly CaptchaChoice[];

/** Product names, shown as they are in every language; "off" is translated. */
const SERVICE_NAMES: Readonly<Record<Exclude<CaptchaChoice, "off">, string>> = {
  turnstile: "Cloudflare Turnstile",
  recaptcha: "Google reCAPTCHA v2",
};

const FORMS = ["login", "passwordReset", "receive", "sharePassword"] as const;

type FlagKey = (typeof FORMS)[number];

type CaptchaValues = Record<FlagKey, boolean> & {
  provider: CaptchaChoice;
  siteKey: string;
  secretKey: string;
};

const SITE_KEY_PATTERN = /^[A-Za-z0-9_-]{0,100}$/;

function valuesOf(settings: CaptchaSettings): CaptchaValues {
  return {
    provider: settings.provider,
    siteKey: settings.siteKey ?? "",
    secretKey: "",
    login: settings.login,
    passwordReset: settings.passwordReset,
    receive: settings.receive,
    sharePassword: settings.sharePassword,
  };
}

function patchOf(current: CaptchaSettings, values: CaptchaValues): CaptchaPatch {
  const { provider, siteKey, secretKey, ...flags } = values;
  // Switched off, the fields below the choice are hidden and stay as saved.
  if (provider === "off") {
    return changedKeys<CaptchaSettings>(current, { provider });
  }
  const secret = secretKey.trim();
  return {
    ...changedKeys<CaptchaSettings>(current, { ...flags, provider, siteKey: siteKey.trim() }),
    ...(secret === "" ? {} : { secretKey: secret }),
  };
}

/** The keys belong to one service: another choice needs its own. */
function keepsSecret(settings: CaptchaSettings, provider: CaptchaChoice): boolean {
  return settings.secretKeyConfigured && provider === settings.provider;
}

function captchaSchema(t: TFunction<"admin">, settings: CaptchaSettings) {
  return z
    .object({
      provider: z.enum(CHOICES),
      siteKey: z.string().trim().regex(SITE_KEY_PATTERN, t("validation.invalid")),
      secretKey: z.string(),
      login: z.boolean(),
      passwordReset: z.boolean(),
      receive: z.boolean(),
      sharePassword: z.boolean(),
    })
    .superRefine((values, context) => {
      if (values.provider === "off") {
        return;
      }
      const missing = (path: "siteKey" | "secretKey") => {
        context.addIssue({ code: "custom", path: [path], message: t("validation.required") });
      };
      if (values.siteKey === "") {
        missing("siteKey");
      }
      if (values.secretKey.trim() === "" && !keepsSecret(settings, values.provider)) {
        missing("secretKey");
      }
    });
}

/**
 * The bot check of the public forms. Saved keys do nothing until one check
 * has passed with them, so wrong keys cannot lock anyone out.
 */
export function CaptchaSettingsForm({ settings }: { settings: CaptchaSettings }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: string) => `${idPrefix}-${field}`;
  const feedback = useActionFeedback<"saved">();
  const update = useUpdateCaptchaSettings();
  const check = useCheckCaptcha();
  const [round, setRound] = useState(0);
  const schema = useMemo(() => captchaSchema(t, settings), [t, settings]);
  const {
    control,
    handleSubmit,
    reset,
    resetField,
    setError,
    setFocus,
    setValue,
    clearErrors,
    formState: { errors, isDirty },
  } = useForm<CaptchaValues>({ resolver: zodResolver(schema), defaultValues: valuesOf(settings) });
  const provider = useWatch({ control, name: "provider" });
  const changed = useSettingsChanges(control, isDirty, schema, (values) =>
    patchOf(settings, values),
  );
  const pending = update.isPending;
  const on = provider !== "off";

  const refused = (error: unknown) => {
    const failure = mapSettingsError(error, t, ["provider", "siteKey", "secretKey"]);
    if (failure === null) {
      return;
    }
    if (failure.kind === "general") {
      feedback.fail(failure.error);
      return;
    }
    const field = failure.key as "provider" | "siteKey" | "secretKey";
    setError(field, { type: "server", message: failure.message });
    setFocus(field);
  };

  function choose(next: CaptchaChoice) {
    setValue("provider", next, { shouldDirty: true });
    clearErrors();
    resetField("secretKey");
    if (next === settings.provider) {
      resetField("siteKey");
    } else {
      setValue("siteKey", "", { shouldDirty: true });
    }
  }

  function submit(values: CaptchaValues) {
    const patch = patchOf(settings, values);
    if (pending || Object.keys(patch).length === 0) {
      return;
    }
    feedback.clear();
    update.mutate(patch, {
      onSuccess: (saved) => {
        reset(valuesOf(saved));
        feedback.succeed("saved");
        // A new service needs the page loaded again: it opens right here.
        window.history.replaceState(window.history.state, "", "#security");
      },
      onError: refused,
    });
  }

  function prove(answer: string | null) {
    if (answer === null || check.isPending) {
      return;
    }
    feedback.clear();
    check.mutate(answer, {
      onError: (error) => {
        setRound((current) => current + 1);
        refused(error);
      },
    });
  }

  const heading = (key: "forms" | "status") => (
    <Divider titlePlacement="start" style={{ marginBlock: token.marginSM }}>
      {t(`settings.captcha.groups.${key}`)}
    </Divider>
  );

  const flag = (key: FlagKey) => (
    <Controller
      key={key}
      name={key}
      control={control}
      render={({ field }) => (
        <Flex align="center" gap={token.marginXS} style={{ marginBottom: token.marginSM }}>
          <Switch id={id(key)} checked={field.value} onChange={field.onChange} disabled={pending} />
          <label htmlFor={id(key)}>{t(`settings.captcha.fields.${key}`)}</label>
        </Flex>
      )}
    />
  );

  // The keys belong to the domain: the box works only when opened there.
  const testable = settings.publicOrigin === window.location.origin;
  const saved = settings.provider !== "off" && settings.siteKey !== null && !changed;

  return (
    <form
      noValidate
      aria-busy={pending}
      onSubmit={(event) => {
        void handleSubmit(submit)(event);
      }}
    >
      <Form layout="vertical" component={false} requiredMark={false} disabled={pending}>
        <Flex vertical gap={token.marginXXS}>
          <FeedbackAlerts feedback={feedback} />
          <FormField
            id={id("provider")}
            label={t("settings.captcha.fields.provider")}
            error={errors.provider?.message}
            extra={
              settings.publicOrigin === null
                ? t("settings.captcha.needsDomain", { section: t("settings.network.title") })
                : on
                  ? t(`settings.captcha.hints.${provider}`)
                  : undefined
            }
          >
            {(aria) => (
              <Controller
                name="provider"
                control={control}
                render={({ field }) => (
                  <Select<CaptchaChoice>
                    {...aria}
                    ref={field.ref}
                    value={field.value}
                    onBlur={field.onBlur}
                    onChange={choose}
                    disabled={pending || (settings.publicOrigin === null && provider === "off")}
                    options={CHOICES.map((choice) => ({
                      value: choice,
                      label: choice === "off" ? t("settings.captcha.off") : SERVICE_NAMES[choice],
                      disabled: choice !== "off" && settings.publicOrigin === null,
                    }))}
                  />
                )}
              />
            )}
          </FormField>
          {on ? (
            <>
              <Flex gap={token.marginSM} wrap>
                <div style={{ flex: "1 1 240px", minWidth: 0 }}>
                  <FormField
                    id={id("siteKey")}
                    label={t("settings.captcha.fields.siteKey")}
                    error={errors.siteKey?.message}
                  >
                    {(aria) => (
                      <Controller
                        name="siteKey"
                        control={control}
                        render={({ field }) => (
                          <Input
                            dir="ltr"
                            {...field}
                            {...aria}
                            autoComplete="off"
                            spellCheck={false}
                          />
                        )}
                      />
                    )}
                  </FormField>
                </div>
                <div style={{ flex: "1 1 240px", minWidth: 0 }}>
                  <FormField
                    id={id("secretKey")}
                    label={t("settings.captcha.fields.secretKey")}
                    error={errors.secretKey?.message}
                    extra={
                      keepsSecret(settings, provider) ? t("settings.captcha.secretKept") : undefined
                    }
                  >
                    {(aria) => (
                      <Controller
                        name="secretKey"
                        control={control}
                        render={({ field }) => (
                          <PasswordInput
                            dir="ltr"
                            {...field}
                            {...aria}
                            autoComplete="new-password"
                          />
                        )}
                      />
                    )}
                  </FormField>
                </div>
              </Flex>
              {heading("forms")}
              {FORMS.map(flag)}
            </>
          ) : null}
          {saved && settings.siteKey !== null && settings.provider !== "off" ? (
            <>
              {heading("status")}
              <Flex vertical align="flex-start" gap={token.marginXS} data-testid="captcha-status">
                <Tag
                  color={settings.active ? "success" : "warning"}
                  variant="filled"
                  style={{ marginInlineEnd: 0 }}
                >
                  {t(settings.active ? "settings.captcha.active" : "settings.captcha.inactive")}
                </Tag>
                <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                  {t(
                    settings.active
                      ? "settings.captcha.activeHint"
                      : "settings.captcha.inactiveHint",
                  )}
                  {testable || settings.active || settings.publicOrigin === null
                    ? null
                    : ` ${t("settings.captcha.openPublic", { url: settings.publicOrigin })}`}
                </Typography.Text>
                {settings.active || !testable ? null : (
                  <div style={{ width: "min(100%, 360px)" }}>
                    <CaptchaWidget
                      key={round}
                      provider={settings.provider}
                      siteKey={settings.siteKey}
                      onAnswer={prove}
                    />
                  </div>
                )}
              </Flex>
            </>
          ) : null}
          <div style={{ marginTop: token.marginSM }}>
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
  );
}
