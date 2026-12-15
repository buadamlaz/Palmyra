import { IconDeviceFloppy } from "@tabler/icons-react";
import { zodResolver } from "@hookform/resolvers/zod";
import { Button, Flex, Form, Input, Select, Switch, theme } from "antd";
import type { TFunction } from "i18next";
import { useId, useMemo } from "react";
import { Controller, useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { FormActions } from "../../../shared/ui/FormActions";
import { localeOptions } from "../../../shared/format/locale";
import { FormField } from "../../../shared/ui/FormField";
import { useUpdateGeneralSettings } from "../api/mutations";
import type { GeneralPatch, GeneralSettings } from "../types";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { changedKeys, mapSettingsError } from "./settingsErrors";
import { useSettingsChanges } from "./useSettingsChanges";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

interface GeneralValues {
  appName: string;
  appDescription: string;
  defaultLocale: string;
  showVersion: boolean;
  poweredByVisible: boolean;
  emailLogoVisible: boolean;
  showHomePage: boolean;
}

const FIELD_OF_KEY: Readonly<Record<string, keyof GeneralValues>> = {
  appName: "appName",
  appDescription: "appDescription",
  defaultLocale: "defaultLocale",
  hideVersion: "showVersion",
  poweredByVisible: "poweredByVisible",
  emailLogoVisible: "emailLogoVisible",
  showHomePage: "showHomePage",
};

function valuesOf(settings: GeneralSettings): GeneralValues {
  return {
    appName: settings.appName,
    appDescription: settings.appDescription,
    defaultLocale: settings.defaultLocale,
    showVersion: !settings.hideVersion,
    poweredByVisible: settings.poweredByVisible,
    emailLogoVisible: settings.emailLogoVisible,
    showHomePage: settings.showHomePage,
  };
}

function patchOf(current: GeneralSettings, values: GeneralValues): GeneralPatch {
  return changedKeys<GeneralSettings>(current, {
    appName: values.appName.trim(),
    appDescription: values.appDescription.trim(),
    defaultLocale: values.defaultLocale,
    hideVersion: !values.showVersion,
    poweredByVisible: values.poweredByVisible,
    emailLogoVisible: values.emailLogoVisible,
    showHomePage: values.showHomePage,
  });
}

function generalSchema(t: TFunction<"admin">) {
  return z.object({
    appName: z.string().trim().min(1, t("validation.required")),
    appDescription: z.string(),
    defaultLocale: z.string().min(1, t("validation.required")),
    showVersion: z.boolean(),
    poweredByVisible: z.boolean(),
    emailLogoVisible: z.boolean(),
    showHomePage: z.boolean(),
  });
}

interface GeneralSettingsFormProps {
  settings: GeneralSettings;
  locales: readonly string[];
}

export function GeneralSettingsForm({ settings, locales }: GeneralSettingsFormProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: string) => `${idPrefix}-${field}`;
  const feedback = useActionFeedback<"saved">();
  const update = useUpdateGeneralSettings();
  const schema = useMemo(() => generalSchema(t), [t]);
  const options = useMemo(() => localeOptions(locales), [locales]);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    setFocus,
    formState: { errors, isDirty },
  } = useForm<GeneralValues>({ resolver: zodResolver(schema), defaultValues: valuesOf(settings) });

  const changed = useSettingsChanges(control, isDirty, schema, (values) =>
    patchOf(settings, values),
  );

  function submit(values: GeneralValues) {
    if (update.isPending) {
      return;
    }
    const patch = patchOf(settings, values);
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
        const failure = mapSettingsError(error, t, Object.keys(FIELD_OF_KEY));
        if (failure === null) {
          return;
        }
        if (failure.kind === "general") {
          feedback.fail(failure.error);
          return;
        }
        const field = FIELD_OF_KEY[failure.key];
        if (field !== undefined) {
          setError(field, { type: "server", message: failure.message });
          setFocus(field);
        }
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
        <Flex vertical gap={token.marginXXS}>
          <FeedbackAlerts feedback={feedback} />
          <FormField
            id={id("appName")}
            label={t("settings.general.appName")}
            error={errors.appName?.message}
          >
            {(control_) => (
              <Controller
                name="appName"
                control={control}
                render={({ field }) => <Input {...field} {...control_} />}
              />
            )}
          </FormField>
          <FormField
            id={id("appDescription")}
            label={t("settings.general.appDescription")}
            error={errors.appDescription?.message}
          >
            {(control_) => (
              <Controller
                name="appDescription"
                control={control}
                render={({ field }) => <Input.TextArea {...field} {...control_} rows={2} />}
              />
            )}
          </FormField>
          <Flex gap={token.marginSM} wrap>
            <div style={{ flex: "1 1 240px" }}>
              <FormField
                id={id("defaultLocale")}
                label={t("settings.general.defaultLocale")}
                error={errors.defaultLocale?.message}
              >
                {(control_) => (
                  <Controller
                    name="defaultLocale"
                    control={control}
                    render={({ field }) => (
                      <Select<string>
                        {...control_}
                        showSearch={{ optionFilterProp: "label" }}
                        value={field.value}
                        onChange={field.onChange}
                        options={options}
                      />
                    )}
                  />
                )}
              </FormField>
            </div>
          </Flex>
          <Controller
            name="showVersion"
            control={control}
            render={({ field }) => (
              <Flex align="center" gap={token.marginXS} style={{ marginBottom: token.marginXS }}>
                <Switch
                  id={id("showVersion")}
                  checked={field.value}
                  onChange={field.onChange}
                  disabled={pending}
                />
                <label htmlFor={id("showVersion")}>{t("settings.general.showVersion")}</label>
              </Flex>
            )}
          />
          <Controller
            name="poweredByVisible"
            control={control}
            render={({ field }) => (
              <Flex align="center" gap={token.marginXS} style={{ marginBottom: token.marginXS }}>
                <Switch
                  id={id("poweredByVisible")}
                  checked={field.value}
                  onChange={field.onChange}
                  disabled={pending}
                />
                <label htmlFor={id("poweredByVisible")}>
                  {t("settings.general.poweredByVisible")}
                </label>
              </Flex>
            )}
          />
          <Controller
            name="emailLogoVisible"
            control={control}
            render={({ field }) => (
              <Flex align="center" gap={token.marginXS} style={{ marginBottom: token.marginXS }}>
                <Switch
                  id={id("emailLogoVisible")}
                  checked={field.value}
                  onChange={field.onChange}
                  disabled={pending}
                />
                <label htmlFor={id("emailLogoVisible")}>
                  {t("settings.general.emailLogoVisible")}
                </label>
              </Flex>
            )}
          />
          <Controller
            name="showHomePage"
            control={control}
            render={({ field }) => (
              <Flex align="center" gap={token.marginXS} style={{ marginBottom: token.marginSM }}>
                <Switch
                  id={id("showHomePage")}
                  checked={field.value}
                  onChange={field.onChange}
                  disabled={pending}
                />
                <label htmlFor={id("showHomePage")}>{t("settings.general.showHomePage")}</label>
              </Flex>
            )}
          />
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
