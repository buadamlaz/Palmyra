import { zodResolver } from "@hookform/resolvers/zod";
import { IconUserEdit } from "@tabler/icons-react";
import { Button, Flex, Form, Input, theme, Typography } from "antd";
import type { TFunction } from "i18next";
import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from "react";
import { Controller, useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { FormField } from "../../../shared/ui/FormField";
import { SettingsSection } from "../../../shared/ui/SettingsSection";
import { useUpdateAccount, useUpdateProfile } from "../api/mutations";
import type { AccountChange, Profile, ProfileChange } from "../types";
import { characters, invalidFields } from "./formErrors";
import { FormActions } from "../../../shared/ui/FormActions";

const DISPLAY_TEXT_MAX = 100;
const CONTROL_CHARACTER = /\p{Cc}/u;
const ICON = { size: 18, stroke: 1.75, "aria-hidden": true, focusable: false } as const;

type ProfileValues = ProfileChange & AccountChange;
type Field = keyof ProfileValues;

const FIELDS = ["firstName", "lastName", "username", "email"] as const satisfies readonly Field[];

const AUTOCOMPLETE: Record<Field, string> = {
  firstName: "given-name",
  lastName: "family-name",
  username: "username",
  email: "email",
};

function profileSchema(t: TFunction<"settings">) {
  const text = z
    .string()
    .trim()
    .min(1, t("profile.validation.required"))
    .refine((value) => characters(value) <= DISPLAY_TEXT_MAX, {
      error: t("profile.validation.tooLong", { max: DISPLAY_TEXT_MAX }),
    })
    .refine((value) => !CONTROL_CHARACTER.test(value), {
      error: t("profile.validation.invalid"),
    });
  return z.object({
    firstName: text,
    lastName: text,
    username: text,
    email: z
      .string()
      .trim()
      .min(1, t("profile.validation.required"))
      .pipe(z.email(t("profile.validation.email"))),
  });
}

function valuesOf(profile: Profile): ProfileValues {
  return {
    firstName: profile.firstName,
    lastName: profile.lastName,
    username: profile.username,
    email: profile.email,
  };
}

interface ProfileFormProps {
  profile: Profile;
  /** The language picker, shown beside the save button as in Palmr v3. */
  language?: ReactNode;
}

/**
 * The Palmr v3 "Profile information" card: name, username and e-mail address.
 * Username and e-mail changes ask for the password again first (the app-wide
 * recent-authentication dialog), then take effect at once.
 */
export function ProfileForm({ profile, language }: ProfileFormProps) {
  const { t } = useTranslation("settings");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: Field) => `${idPrefix}-${field}`;
  const inFlight = useRef(false);
  const [failure, setFailure] = useState<unknown>(null);
  const [saved, setSaved] = useState(false);
  const updateProfile = useUpdateProfile();
  // Also reports the failure of a change replayed after the password prompt.
  const updateAccount = useUpdateAccount({
    onFailure: (error) => {
      applyError(error);
    },
  });
  const schema = useMemo(() => profileSchema(t), [t]);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    setFocus,
    formState: { errors, isDirty, isSubmitting },
  } = useForm<ProfileValues>({
    resolver: zodResolver(schema),
    defaultValues: valuesOf(profile),
  });

  // A change confirmed after the password prompt arrives as a new profile.
  useEffect(() => {
    reset(valuesOf(profile));
  }, [profile, reset]);

  function applyError(error: unknown) {
    if (!(error instanceof ApiError)) {
      setFailure(error);
      return;
    }
    switch (error.code) {
      case "AUTH_RECENT_AUTH_REQUIRED":
        return;
      case "USER_EMAIL_TAKEN":
        setError("email", { type: "server", message: t("message.emailTaken", { ns: "errors" }) });
        setFocus("email");
        return;
      case "USER_USERNAME_TAKEN":
        setError("username", {
          type: "server",
          message: t("message.usernameTaken", { ns: "errors" }),
        });
        setFocus("username");
        return;
      default: {
        const fields = invalidFields(error, FIELDS);
        if (fields.length === 0) {
          setFailure(error);
          return;
        }
        for (const field of fields) {
          setError(field, {
            type: "server",
            message:
              field === "email" ? t("profile.validation.email") : t("profile.validation.invalid"),
          });
        }
        setFocus(fields[0] ?? "firstName");
      }
    }
  }

  async function submit(values: ProfileValues) {
    if (inFlight.current) {
      return;
    }
    inFlight.current = true;
    setFailure(null);
    setSaved(false);
    try {
      let latest = profile;
      if (values.firstName !== profile.firstName || values.lastName !== profile.lastName) {
        latest = await updateProfile.mutateAsync({
          firstName: values.firstName,
          lastName: values.lastName,
        });
      }
      const account: Partial<AccountChange> = {};
      if (values.username !== profile.username) {
        account.username = values.username;
      }
      if (values.email !== profile.email) {
        account.email = values.email;
      }
      if (Object.keys(account).length > 0) {
        try {
          latest = await updateAccount.mutateAsync(account);
        } catch {
          return; // reported through onFailure
        }
      }
      reset(valuesOf(latest));
      setSaved(true);
    } catch (error) {
      applyError(error);
    } finally {
      inFlight.current = false;
    }
  }

  function field(name: Field) {
    return (
      <FormField id={id(name)} label={t(`profile.${name}`)} error={errors[name]?.message}>
        {(fieldProps) => (
          <Controller
            name={name}
            control={control}
            render={({ field: input }) => (
              <Input
                {...input}
                {...fieldProps}
                type={name === "email" ? "email" : "text"}
                autoComplete={AUTOCOMPLETE[name]}
                maxLength={name === "email" ? undefined : DISPLAY_TEXT_MAX}
                onChange={(event) => {
                  setSaved(false);
                  input.onChange(event);
                }}
              />
            )}
          />
        )}
      </FormField>
    );
  }

  return (
    <SettingsSection
      title={t("profile.title")}
      description={t("profile.description")}
      testId="settings-profile"
    >
      <form
        noValidate
        aria-busy={isSubmitting}
        onSubmit={(event) => {
          void handleSubmit(submit)(event);
        }}
      >
        <Form layout="vertical" component={false} requiredMark={false} disabled={isSubmitting}>
          {failure === null ? null : (
            <div style={{ marginBottom: token.marginLG }}>
              <ErrorAlert error={failure} />
            </div>
          )}
          <Flex gap={token.margin} wrap>
            <div style={{ flex: "1 1 240px", minWidth: 0 }}>{field("firstName")}</div>
            <div style={{ flex: "1 1 240px", minWidth: 0 }}>{field("lastName")}</div>
          </Flex>
          {field("username")}
          {field("email")}
          <FormActions
            start={
              language === undefined ? undefined : (
                <div
                  // design-ok: the language picker keeps a select width at the left of the row
                  style={{ maxWidth: 360 }}
                >
                  {language}
                </div>
              )
            }
          >
            <Typography.Text type="success" role="status">
              {saved ? t("profile.saved") : null}
            </Typography.Text>
            <Button
              type="primary"
              htmlType="submit"
              icon={<IconUserEdit {...ICON} />}
              loading={isSubmitting}
              disabled={!isDirty && !isSubmitting}
            >
              {t("profile.save")}
            </Button>
          </FormActions>
        </Form>
      </form>
    </SettingsSection>
  );
}
