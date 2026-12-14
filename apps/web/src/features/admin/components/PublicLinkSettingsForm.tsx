import { IconDeviceFloppy } from "@tabler/icons-react";
import { zodResolver } from "@hookform/resolvers/zod";
import { Button, Divider, Flex, Form, InputNumber, Switch, theme, Typography } from "antd";
import type { TFunction } from "i18next";
import { useId, useMemo } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { FormActions } from "../../../shared/ui/FormActions";
import { FormField } from "../../../shared/ui/FormField";
import { useUpdatePublicLinkSettings } from "../api/mutations";
import type { PublicLinkPatch, PublicLinkSettings } from "../types";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { mapSettingsError } from "./settingsErrors";
import { useSettingsChanges } from "./useSettingsChanges";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

interface PublicLinkValues {
  unlimited: boolean;
  days: number | null;
  mailEnabled: boolean;
  mailHourly: number | null;
}

/** The server's bounds for the instance-wide hourly link mail limit. */
export const LINK_MAIL_HOURLY_MIN = 1;
export const LINK_MAIL_HOURLY_MAX = 100_000;

const FIELD_OF: Readonly<Record<string, "days" | "mailEnabled" | "mailHourly">> = {
  maxPublicLinkLifetimeDays: "days",
  linkMailEnabled: "mailEnabled",
  linkMailInstanceHourlyLimit: "mailHourly",
};

function valuesOf(settings: PublicLinkSettings): PublicLinkValues {
  return {
    unlimited: settings.maxPublicLinkLifetimeDays === null,
    days: settings.maxPublicLinkLifetimeDays,
    mailEnabled: settings.linkMailEnabled,
    mailHourly: settings.linkMailInstanceHourlyLimit,
  };
}

export function publicLinkPatchOf(
  current: PublicLinkSettings,
  values: PublicLinkValues,
): PublicLinkPatch {
  const patch: PublicLinkPatch = {};
  const next = values.unlimited ? null : values.days;
  if (next !== current.maxPublicLinkLifetimeDays) {
    patch.maxPublicLinkLifetimeDays = next;
  }
  if (values.mailEnabled !== current.linkMailEnabled) {
    patch.linkMailEnabled = values.mailEnabled;
  }
  if (values.mailHourly !== null && values.mailHourly !== current.linkMailInstanceHourlyLimit) {
    patch.linkMailInstanceHourlyLimit = values.mailHourly;
  }
  return patch;
}

function publicLinkSchema(t: TFunction<"admin">) {
  return z
    .object({
      unlimited: z.boolean(),
      days: z.number().nullable(),
      mailEnabled: z.boolean(),
      mailHourly: z.number().nullable(),
    })
    .superRefine((values, context) => {
      if (values.mailHourly === null) {
        context.addIssue({
          code: "custom",
          path: ["mailHourly"],
          message: t("validation.required"),
        });
      } else if (
        !Number.isInteger(values.mailHourly) ||
        values.mailHourly < LINK_MAIL_HOURLY_MIN ||
        values.mailHourly > LINK_MAIL_HOURLY_MAX
      ) {
        context.addIssue({
          code: "custom",
          path: ["mailHourly"],
          message: t("validation.between", {
            min: LINK_MAIL_HOURLY_MIN,
            max: LINK_MAIL_HOURLY_MAX,
          }),
        });
      }
      if (values.unlimited) {
        return;
      }
      if (values.days === null) {
        context.addIssue({ code: "custom", path: ["days"], message: t("validation.required") });
      } else if (!Number.isInteger(values.days)) {
        context.addIssue({ code: "custom", path: ["days"], message: t("validation.integer") });
      }
    });
}

export function PublicLinkSettingsForm({ settings }: { settings: PublicLinkSettings }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: string) => `${idPrefix}-${field}`;
  const feedback = useActionFeedback<"saved">();
  const update = useUpdatePublicLinkSettings();
  const schema = useMemo(() => publicLinkSchema(t), [t]);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    setFocus,
    formState: { errors, isDirty },
  } = useForm<PublicLinkValues>({
    resolver: zodResolver(schema),
    defaultValues: valuesOf(settings),
  });
  const unlimited = useWatch({ control, name: "unlimited" });
  const mailEnabled = useWatch({ control, name: "mailEnabled" });

  const changed = useSettingsChanges(control, isDirty, schema, (values) =>
    publicLinkPatchOf(settings, values),
  );

  function submit(values: PublicLinkValues) {
    if (update.isPending) {
      return;
    }
    const patch = publicLinkPatchOf(settings, values);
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
        const failure = mapSettingsError(error, t, Object.keys(FIELD_OF));
        if (failure === null) {
          return;
        }
        if (failure.kind === "general") {
          feedback.fail(failure.error);
          return;
        }
        const field = FIELD_OF[failure.key] ?? "days";
        setError(field, { type: "server", message: failure.message });
        setFocus(field);
      },
    });
  }

  const pending = update.isPending;

  return (
    <form
      noValidate
      aria-busy={pending}
      onSubmit={(event) => {
        void handleSubmit(submit)(event);
      }}
    >
      <Form layout="vertical" component={false} requiredMark={false} disabled={pending}>
        <Flex vertical gap={token.marginXS}>
          <FeedbackAlerts feedback={feedback} />
          <Controller
            name="unlimited"
            control={control}
            render={({ field }) => (
              <Flex align="center" gap={token.marginXS}>
                <Switch
                  id={id("unlimited")}
                  checked={field.value}
                  onChange={field.onChange}
                  disabled={pending}
                />
                <label htmlFor={id("unlimited")}>{t("settings.publicLinks.noMaximum")}</label>
              </Flex>
            )}
          />
          <FormField
            id={id("days")}
            label={t("settings.publicLinks.maxLifetime")}
            error={errors.days?.message}
            extra={t("settings.publicLinks.hint")}
          >
            {(control_) => (
              <Controller
                name="days"
                control={control}
                render={({ field }) => (
                  <InputNumber
                    {...control_}
                    precision={0}
                    disabled={unlimited || pending}
                    value={field.value}
                    onChange={field.onChange}
                    suffix={t("units.days")}
                    style={{ width: "100%" }}
                  />
                )}
              />
            )}
          </FormField>
          <Divider titlePlacement="start" style={{ marginBlock: token.marginSM }}>
            {t("settings.publicLinks.mailGroup")}
          </Divider>
          <Controller
            name="mailEnabled"
            control={control}
            render={({ field }) => (
              <Flex vertical gap={2} style={{ marginBottom: token.marginSM }}>
                <Flex align="center" gap={token.marginXS}>
                  <Switch
                    id={id("mailEnabled")}
                    checked={field.value}
                    onChange={field.onChange}
                    disabled={pending}
                  />
                  <label htmlFor={id("mailEnabled")}>{t("settings.publicLinks.mailEnabled")}</label>
                </Flex>
                <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                  {t("settings.publicLinks.mailEnabledHint")}
                </Typography.Text>
              </Flex>
            )}
          />
          <FormField
            id={id("mailHourly")}
            label={t("settings.publicLinks.mailHourly")}
            error={errors.mailHourly?.message}
            extra={t("settings.publicLinks.mailHourlyHint")}
          >
            {(control_) => (
              <Controller
                name="mailHourly"
                control={control}
                render={({ field }) => (
                  <InputNumber
                    {...control_}
                    precision={0}
                    disabled={!mailEnabled || pending}
                    value={field.value}
                    onChange={field.onChange}
                    suffix={t("units.mailsPerHour")}
                    style={{ width: "100%" }}
                  />
                )}
              />
            )}
          </FormField>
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
        </Flex>
      </Form>
    </form>
  );
}
