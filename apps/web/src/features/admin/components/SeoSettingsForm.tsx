import { IconDeviceFloppy } from "@tabler/icons-react";
import { zodResolver } from "@hookform/resolvers/zod";
import { Alert, Button, Divider, Flex, Form, Input, Switch, Table, theme, Typography } from "antd";
import type { ColumnsType } from "antd/es/table";
import type { TFunction } from "i18next";
import { useId, useMemo } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { FormActions } from "../../../shared/ui/FormActions";
import { FormField } from "../../../shared/ui/FormField";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import { useUpdateSeoSettings } from "../api/mutations";
import type { SeoPatch, SeoSettings } from "../types";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { changedKeys, mapSettingsError } from "./settingsErrors";
import { useSettingsChanges } from "./useSettingsChanges";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** The server's bounds. */
const TITLE_MAX = 100;
const DESCRIPTION_MAX = 300;
const CODE_MAX = 100;
const CODE_PATTERN = /^[A-Za-z0-9_-]*$/;
const ANALYTICS_PATTERN = /^(G-[A-Z0-9]{4,20})?$/;

interface SeoValues {
  title: string;
  description: string;
  homeIndex: boolean;
  homeFollow: boolean;
  shareIndex: boolean;
  shareFollow: boolean;
  verificationCode: string;
  analyticsId: string;
}

type RobotsField = "homeIndex" | "homeFollow" | "shareIndex" | "shareFollow";

interface RobotsRow {
  key: "home" | "shares";
  index: RobotsField;
  follow: RobotsField;
}

const ROBOTS_ROWS: readonly RobotsRow[] = [
  { key: "home", index: "homeIndex", follow: "homeFollow" },
  { key: "shares", index: "shareIndex", follow: "shareFollow" },
];

function valuesOf(settings: SeoSettings): SeoValues {
  return {
    ...settings,
    title: settings.title ?? "",
    verificationCode: settings.verificationCode ?? "",
    analyticsId: settings.analyticsId ?? "",
  };
}

function textOrNull(text: string): string | null {
  const trimmed = text.trim();
  return trimmed === "" ? null : trimmed;
}

function patchOf(current: SeoSettings, values: SeoValues): SeoPatch {
  return changedKeys<SeoSettings>(current, {
    ...values,
    title: textOrNull(values.title),
    description: values.description.trim(),
    verificationCode: textOrNull(values.verificationCode),
    analyticsId: textOrNull(values.analyticsId),
  });
}

function seoSchema(t: TFunction<"admin">) {
  return z.object({
    title: z.string().max(TITLE_MAX),
    description: z.string().max(DESCRIPTION_MAX),
    homeIndex: z.boolean(),
    homeFollow: z.boolean(),
    shareIndex: z.boolean(),
    shareFollow: z.boolean(),
    verificationCode: z
      .string()
      .trim()
      .max(CODE_MAX, t("validation.invalid"))
      .regex(CODE_PATTERN, t("validation.invalid")),
    analyticsId: z.string().trim().toUpperCase().regex(ANALYTICS_PATTERN, t("validation.invalid")),
  });
}

/** How the public pages are titled and what search engines may do with them. */
export function SeoSettingsForm({ settings }: { settings: SeoSettings }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: string) => `${idPrefix}-${field}`;
  const feedback = useActionFeedback<"saved">();
  const update = useUpdateSeoSettings();
  const schema = useMemo(() => seoSchema(t), [t]);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    setFocus,
    formState: { errors, isDirty },
  } = useForm<SeoValues>({ resolver: zodResolver(schema), defaultValues: valuesOf(settings) });
  const shareIndex = useWatch({ control, name: "shareIndex" });

  const changed = useSettingsChanges(control, isDirty, schema, (values) =>
    patchOf(settings, values),
  );

  function submit(values: SeoValues) {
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
        const failure = mapSettingsError(error, t, Object.keys(settings));
        if (failure === null) {
          return;
        }
        if (failure.kind === "general") {
          feedback.fail(failure.error);
          return;
        }
        const field = failure.key as keyof SeoValues;
        setError(field, { type: "server", message: failure.message });
        setFocus(field);
      },
    });
  }

  const pending = update.isPending;

  const robotsSwitch = (row: RobotsRow, column: "index" | "follow") => (
    <Controller
      name={row[column]}
      control={control}
      render={({ field }) => (
        <Switch
          aria-label={`${t(`settings.seo.${row.key}`)}: ${t(`settings.seo.${column}`)}`}
          checked={field.value}
          onChange={field.onChange}
          disabled={pending}
        />
      )}
    />
  );
  const columns: ColumnsType<RobotsRow> = [
    {
      title: t("settings.seo.page"),
      key: "page",
      render: (_, row) => t(`settings.seo.${row.key}`),
    },
    {
      title: t("settings.seo.index"),
      key: "index",
      align: "center",
      render: (_, row) => robotsSwitch(row, "index"),
    },
    {
      title: t("settings.seo.follow"),
      key: "follow",
      align: "center",
      render: (_, row) => robotsSwitch(row, "follow"),
    },
  ];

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
            id={id("title")}
            label={t("settings.seo.pageTitle")}
            error={errors.title?.message}
            extra={t("settings.seo.pageTitleHint")}
          >
            {(control_) => (
              <Controller
                name="title"
                control={control}
                render={({ field }) => <Input {...field} {...control_} maxLength={TITLE_MAX} />}
              />
            )}
          </FormField>
          <FormField
            id={id("description")}
            label={t("settings.seo.siteDescription")}
            error={errors.description?.message}
          >
            {(control_) => (
              <Controller
                name="description"
                control={control}
                render={({ field }) => (
                  <Input.TextArea {...field} {...control_} rows={2} maxLength={DESCRIPTION_MAX} />
                )}
              />
            )}
          </FormField>
          <FormField
            id={id("verificationCode")}
            label={t("settings.seo.verification")}
            error={errors.verificationCode?.message}
            extra={t("settings.seo.verificationHint")}
          >
            {(control_) => (
              <Controller
                name="verificationCode"
                control={control}
                render={({ field }) => <Input {...field} {...control_} />}
              />
            )}
          </FormField>
          <FormField
            id={id("analyticsId")}
            label={t("settings.seo.analytics")}
            error={errors.analyticsId?.message}
            extra={t("settings.seo.analyticsHint")}
          >
            {(control_) => (
              <Controller
                name="analyticsId"
                control={control}
                render={({ field }) => <Input {...field} {...control_} />}
              />
            )}
          </FormField>
          <Divider titlePlacement="start" style={{ marginBlock: token.marginSM }}>
            {t("settings.seo.search")}
          </Divider>
          <Flex vertical gap={token.marginSM} style={{ marginBottom: token.marginSM }}>
            <TableFrame testId="seo-robots-table">
              <Table<RobotsRow>
                rowKey="key"
                size="middle"
                columns={columns}
                components={{ header: { cell: TableHeaderCell } }}
                dataSource={[...ROBOTS_ROWS]}
                pagination={false}
                aria-label={t("settings.seo.search")}
              />
            </TableFrame>
            {shareIndex ? (
              <Alert type="warning" showIcon title={t("settings.seo.shareWarning")} />
            ) : null}
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {t("settings.seo.closedNote")}
            </Typography.Text>
          </Flex>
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
