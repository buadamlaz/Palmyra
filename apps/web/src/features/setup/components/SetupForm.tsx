import { zodResolver } from "@hookform/resolvers/zod";
import {
  IconArrowLeft,
  IconArrowRight,
  IconCheck,
  IconServer,
  IconUserShield,
} from "@tabler/icons-react";
import { Alert, Button, Form, Input, Select, Steps, theme, Typography } from "antd";
import type { TFunction } from "i18next";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Controller, type FieldPath, useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import {
  ApiError,
  detailFields,
  ErrorAlert,
  type ErrorCode,
  isApiErrorCode,
  presentError,
} from "../../../shared/errors";
import {
  isLocalHttpHost,
  isPublicOriginInput,
  normalizeOriginInput,
  suggestedPublicUrl,
} from "../../../shared/api/publicOrigin";

/**
 * Setup opened over plain http on an internet address (a VPS by its IP):
 * such an address cannot be the public one, so after setup it stops
 * answering. Said up front, before the owner locks themselves out.
 */
function openedOverInternetHttp(location: Location = window.location): boolean {
  return location.protocol === "http:" && !isLocalHttpHost(location.hostname);
}
import { localeOptions } from "../../../shared/format/locale";
import { FormActions } from "../../../shared/ui/FormActions";
import { FormField } from "../../../shared/ui/FormField";
import { type SetupRequest, useCompleteSetup } from "../api/mutations";
import { PasswordInput } from "../../../shared/ui/PasswordInput";

export const DEFAULT_APP_NAME = "Palmyra";

const PUBLIC_URL_EXAMPLE = "https://files.example.com";

const DISPLAY_TEXT_MAX = 100;
const USERNAME_MIN = 3;
const USERNAME_MAX = 64;
const EMAIL_MAX = 254;
const EMAIL_SHAPE = /^[^\s@]+@[^\s@]+$/;

/** The form keeps the optional public address and the setup code as text; blank means none. */
type SetupValues = Omit<SetupRequest, "publicUrl" | "setupCode"> & {
  publicUrl: string;
  setupCode: string;
};

type SetupField = FieldPath<SetupValues>;

const SETUP_FIELDS: readonly SetupField[] = [
  "setupCode",
  "appName",
  "locale",
  "publicUrl",
  "firstName",
  "lastName",
  "username",
  "email",
  "password",
];

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** The wizard's two steps: the instance first, then its first administrator. */
type SetupStep = 0 | 1;

const STEP_FIELDS: Record<SetupStep, readonly SetupField[]> = {
  0: ["setupCode", "appName", "locale", "publicUrl"],
  1: ["firstName", "lastName", "username", "email", "password"],
};

function stepOf(field: SetupField): SetupStep {
  return STEP_FIELDS[0].includes(field) ? 0 : 1;
}

const FIELD_ERRORS: Partial<Record<ErrorCode, SetupField>> = {
  USER_EMAIL_TAKEN: "email",
  USER_USERNAME_TAKEN: "username",
  PASSWORD_POLICY_VIOLATION: "password",
  SETUP_CODE_INVALID: "setupCode",
};

function characters(value: string): number {
  return Array.from(value).length;
}

function setupSchema(t: TFunction<"setup">, passwordMinLength: number, codeRequired: boolean) {
  const required = t("validation.required");
  const displayText = z
    .string()
    .trim()
    .min(1, required)
    .refine((value) => characters(value) <= DISPLAY_TEXT_MAX, {
      error: t("validation.tooLong", { max: DISPLAY_TEXT_MAX }),
    });
  return z.object({
    setupCode: z.string().refine((value) => !codeRequired || value.trim() !== "", {
      error: required,
    }),
    appName: displayText,
    firstName: displayText,
    lastName: displayText,
    username: z
      .string()
      .min(1, required)
      .refine((value) => characters(value) >= USERNAME_MIN && characters(value) <= USERNAME_MAX, {
        error: t("validation.usernameLength", { min: USERNAME_MIN, max: USERNAME_MAX }),
      }),
    email: z
      .string()
      .min(1, required)
      .refine((value) => characters(value) <= EMAIL_MAX && EMAIL_SHAPE.test(value), {
        error: t("validation.email"),
      }),
    password: z
      .string()
      .min(1, required)
      .refine((value) => characters(value) >= passwordMinLength, {
        error: t("validation.passwordLength", { minLength: passwordMinLength }),
      }),
    locale: z.string().min(1, required),
    publicUrl: z
      .string()
      .refine((value) => normalizeOriginInput(value) === "" || isPublicOriginInput(value), {
        error: t("validation.publicUrl"),
      }),
  });
}

/** The request as sent: `publicUrl` and `setupCode` only when typed. */
function requestOf({ publicUrl, setupCode, ...values }: SetupValues): SetupRequest {
  const typed = normalizeOriginInput(publicUrl);
  const code = setupCode.trim();
  return {
    ...values,
    ...(typed === "" ? {} : { publicUrl: typed }),
    ...(code === "" ? {} : { setupCode: code }),
  };
}

function isSetupField(value: string): value is SetupField {
  return (SETUP_FIELDS as readonly string[]).includes(value);
}

interface SetupFormProps {
  defaultLocale: string;
  supportedLocales: readonly string[];
  passwordMinLength: number | undefined;
  /** `PALMYRA_BASE_URL`: shown read-only, never sent. */
  lockedPublicUrl: string | undefined;
  /** Setup asks for the one-time code from the server log. */
  setupCodeRequired: boolean;
  onSetupFinished: () => Promise<void>;
}

export function SetupForm({
  defaultLocale,
  supportedLocales,
  passwordMinLength,
  lockedPublicUrl,
  setupCodeRequired,
  onSetupFinished,
}: SetupFormProps) {
  const { t } = useTranslation(["setup", "errors"]);
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: SetupField) => `${idPrefix}-${field}`;
  const inFlight = useRef(false);
  const [failure, setFailure] = useState<unknown>(null);
  const completeSetup = useCompleteSetup();
  const policyReady = passwordMinLength !== undefined;
  const schema = useMemo(
    () => setupSchema(t as TFunction<"setup">, passwordMinLength ?? 0, setupCodeRequired),
    [t, passwordMinLength, setupCodeRequired],
  );
  const options = useMemo(() => localeOptions(supportedLocales), [supportedLocales]);
  const [step, setStep] = useState<SetupStep>(0);
  const stepHeading = useRef<HTMLHeadingElement>(null);
  /** What takes the focus once a step change has rendered. */
  const pendingFocus = useRef<SetupField | "heading" | null>(null);
  const {
    control,
    handleSubmit,
    setError,
    setFocus,
    trigger,
    formState: { errors, isSubmitting },
  } = useForm<SetupValues>({
    resolver: zodResolver(schema),
    defaultValues: {
      appName: DEFAULT_APP_NAME,
      firstName: "",
      lastName: "",
      username: "",
      email: "",
      password: "",
      locale: defaultLocale,
      publicUrl: suggestedPublicUrl(),
      setupCode: "",
    },
  });

  useEffect(() => {
    setFocus(setupCodeRequired ? "setupCode" : "appName");
  }, [setFocus, setupCodeRequired]);

  // A step change moves the focus to the new step's heading (or, after a
  // refused field, to that field), so keyboard and screen reader users land
  // where the page changed.
  useEffect(() => {
    const target = pendingFocus.current;
    pendingFocus.current = null;
    if (target === "heading") {
      stepHeading.current?.focus();
    } else if (target !== null) {
      setFocus(target);
    }
  }, [step, setFocus]);

  /** Shows the step that holds `field` and puts the focus on it. */
  function revealField(field: SetupField) {
    const target = stepOf(field);
    if (target === step) {
      setFocus(field);
      return;
    }
    pendingFocus.current = field;
    setStep(target);
  }

  function goTo(next: SetupStep) {
    pendingFocus.current = "heading";
    setStep(next);
  }

  /** The first step only checks its own fields; nothing is sent until the end. */
  async function next() {
    if (await trigger(STEP_FIELDS[0], { shouldFocus: true })) {
      goTo(1);
    }
  }

  function applyFieldErrors(error: unknown): boolean {
    if (!(error instanceof ApiError)) {
      return false;
    }
    const field = FIELD_ERRORS[error.code];
    if (field !== undefined) {
      setError(field, {
        type: "server",
        message: t(presentError(error).presentation.i18nKey, { ns: "errors" }),
      });
      revealField(field);
      return true;
    }
    if (error.code === "VALIDATION_ERROR") {
      const invalid = detailFields(error).filter(isSetupField);
      invalid.forEach((name) => {
        setError(name, {
          type: "server",
          message: name === "publicUrl" ? t("validation.publicUrl") : t("validation.invalid"),
        });
      });
      const first = invalid.find((name) => stepOf(name) === 0) ?? invalid[0];
      if (first !== undefined) {
        revealField(first);
      }
    }
    return false;
  }

  async function submit(values: SetupValues) {
    if (inFlight.current) {
      return;
    }
    inFlight.current = true;
    setFailure(null);
    try {
      try {
        await completeSetup.mutateAsync(
          requestOf(lockedPublicUrl === undefined ? values : { ...values, publicUrl: "" }),
        );
      } catch (error) {
        if (isApiErrorCode(error, "SETUP_ALREADY_COMPLETED")) {
          setFailure(error);
          await onSetupFinished();
          return;
        }
        if (!applyFieldErrors(error)) {
          setFailure(error);
        }
        return;
      }
      await onSetupFinished();
    } catch (error) {
      setFailure(error);
    } finally {
      inFlight.current = false;
    }
  }

  const stepTitle = {
    level: 2 as const,
    tabIndex: -1,
    style: {
      margin: 0,
      marginBottom: token.marginSM,
      fontSize: token.fontSize,
      lineHeight: token.lineHeight,
      fontWeight: token.fontWeightStrong,
      outline: "none",
    },
  };

  return (
    <form
      noValidate
      aria-busy={isSubmitting}
      onSubmit={(event) => {
        if (step === 0) {
          event.preventDefault();
          void next();
          return;
        }
        void handleSubmit(submit, (invalid) => {
          const first = SETUP_FIELDS.find((name) => invalid[name] !== undefined);
          if (first !== undefined) {
            revealField(first);
          }
        })(event);
      }}
    >
      <Form layout="vertical" component={false} requiredMark={false} disabled={isSubmitting}>
        <Steps
          size="small"
          current={step}
          style={{ marginBottom: token.marginLG }}
          items={[
            {
              title: t("instanceSection"),
              icon: step > 0 ? <IconCheck {...ICON} /> : <IconServer {...ICON} />,
            },
            { title: t("accountSection"), icon: <IconUserShield {...ICON} /> },
          ]}
        />

        {failure === null ? null : (
          <div style={{ marginBottom: token.marginLG }}>
            <ErrorAlert error={failure} />
          </div>
        )}

        {step === 0 ? (
          <section aria-labelledby={`${idPrefix}-instance`} data-testid="setup-step-instance">
            <Typography.Title id={`${idPrefix}-instance`} ref={stepHeading} {...stepTitle}>
              {t("instanceSection")}
            </Typography.Title>
            {setupCodeRequired ? (
              <FormField
                id={id("setupCode")}
                label={t("setupCode")}
                error={errors.setupCode?.message}
                extra={t("setupCodeHint")}
              >
                {(aria) => (
                  <Controller
                    name="setupCode"
                    control={control}
                    render={({ field }) => (
                      <Input
                        dir="ltr"
                        {...field}
                        {...aria}
                        size="large"
                        autoComplete="off"
                        autoCapitalize="characters"
                        spellCheck={false}
                        placeholder="ABCD-EFGH-JKLM"
                      />
                    )}
                  />
                )}
              </FormField>
            ) : null}
            <FormField id={id("appName")} label={t("appName")} error={errors.appName?.message}>
              {(aria) => (
                <Controller
                  name="appName"
                  control={control}
                  render={({ field }) => (
                    <Input {...field} {...aria} size="large" autoComplete="organization" />
                  )}
                />
              )}
            </FormField>
            <FormField
              id={id("locale")}
              label={t("locale")}
              error={errors.locale?.message}
              extra={t("localeHelp")}
            >
              {(aria) => (
                <Controller
                  name="locale"
                  control={control}
                  render={({ field: { ref, value, onChange, onBlur } }) => (
                    <Select
                      ref={ref}
                      {...aria}
                      size="large"
                      value={value}
                      onChange={onChange}
                      onBlur={onBlur}
                      options={options}
                      showSearch={{ optionFilterProp: "label" }}
                    />
                  )}
                />
              )}
            </FormField>
            <FormField
              id={id("publicUrl")}
              label={t("publicUrl")}
              error={errors.publicUrl?.message}
              extra={lockedPublicUrl === undefined ? t("publicUrlHint") : t("publicUrlLockedHint")}
            >
              {(aria) =>
                lockedPublicUrl !== undefined ? (
                  <Input {...aria} size="large" value={lockedPublicUrl} readOnly disabled />
                ) : (
                  <Controller
                    name="publicUrl"
                    control={control}
                    render={({ field }) => (
                      <Input
                        dir="ltr"
                        {...field}
                        {...aria}
                        size="large"
                        type="url"
                        inputMode="url"
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        placeholder={PUBLIC_URL_EXAMPLE}
                      />
                    )}
                  />
                )
              }
            </FormField>
            {lockedPublicUrl === undefined && openedOverInternetHttp() ? (
              <Alert type="warning" showIcon title={t("publicUrlHttpWarning")} />
            ) : null}
          </section>
        ) : (
          <section aria-labelledby={`${idPrefix}-account`} data-testid="setup-step-account">
            <Typography.Title id={`${idPrefix}-account`} ref={stepHeading} {...stepTitle}>
              {t("accountSection")}
            </Typography.Title>
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(10rem, 1fr))",
                columnGap: token.marginSM,
              }}
            >
              <FormField
                id={id("firstName")}
                label={t("firstName")}
                error={errors.firstName?.message}
              >
                {(aria) => (
                  <Controller
                    name="firstName"
                    control={control}
                    render={({ field }) => (
                      <Input {...field} {...aria} size="large" autoComplete="given-name" />
                    )}
                  />
                )}
              </FormField>

              <FormField id={id("lastName")} label={t("lastName")} error={errors.lastName?.message}>
                {(aria) => (
                  <Controller
                    name="lastName"
                    control={control}
                    render={({ field }) => (
                      <Input {...field} {...aria} size="large" autoComplete="family-name" />
                    )}
                  />
                )}
              </FormField>
            </div>
            <FormField id={id("username")} label={t("username")} error={errors.username?.message}>
              {(aria) => (
                <Controller
                  name="username"
                  control={control}
                  render={({ field }) => (
                    <Input
                      dir="auto"
                      {...field}
                      {...aria}
                      size="large"
                      autoComplete="username"
                      autoCapitalize="none"
                      spellCheck={false}
                    />
                  )}
                />
              )}
            </FormField>
            <FormField id={id("email")} label={t("email")} error={errors.email?.message}>
              {(aria) => (
                <Controller
                  name="email"
                  control={control}
                  render={({ field }) => (
                    <Input
                      dir="ltr"
                      {...field}
                      {...aria}
                      size="large"
                      type="email"
                      inputMode="email"
                      autoComplete="email"
                      autoCapitalize="none"
                      spellCheck={false}
                    />
                  )}
                />
              )}
            </FormField>
            <FormField
              id={id("password")}
              label={t("password")}
              error={errors.password?.message}
              extra={
                <span style={{ display: "inline-block", minHeight: "1lh" }}>
                  {policyReady ? t("passwordHint", { minLength: passwordMinLength }) : null}
                </span>
              }
            >
              {(aria) => (
                <Controller
                  name="password"
                  control={control}
                  render={({ field }) => (
                    <PasswordInput {...field} {...aria} size="large" autoComplete="new-password" />
                  )}
                />
              )}
            </FormField>
          </section>
        )}

        <div style={{ marginTop: token.marginLG }}>
          {/* Each step has its own action row (a distinct key): React must not
              turn the Back button into the Next submit button during the same
              click, or the browser submits the form and the wizard jumps
              straight forward again. */}
          {step === 0 ? (
            <FormActions key="instance-actions">
              <Button
                type="primary"
                htmlType="submit"
                size="large"
                icon={<IconArrowRight {...ICON} />}
                iconPlacement="end"
              >
                {t("next")}
              </Button>
            </FormActions>
          ) : (
            <FormActions key="account-actions">
              <Button
                size="large"
                icon={<IconArrowLeft {...ICON} />}
                disabled={isSubmitting}
                onClick={(event) => {
                  event.preventDefault();
                  goTo(0);
                }}
              >
                {t("back")}
              </Button>
              <Button
                type="primary"
                htmlType="submit"
                size="large"
                icon={<IconCheck {...ICON} />}
                loading={isSubmitting}
                disabled={!policyReady}
              >
                {t("submit")}
              </Button>
            </FormActions>
          )}
        </div>
      </Form>
    </form>
  );
}
