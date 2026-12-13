import { Flex, Select, theme, Typography } from "antd";
import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { localeDisplayName, localeOptions } from "../../../shared/format/locale";
import { SettingsSection } from "../../../shared/ui/SettingsSection";
import { useUpdatePreferences } from "../api/mutations";
import type { Preferences } from "../types";

/** The option that makes the account follow the instance language. */
const SITE_DEFAULT = "";

interface LanguageFormProps {
  preferences: Preferences;
  locales: readonly string[];
  /** The instance default language, shown in the "Site default" option. */
  defaultLocale: string;
}

/**
 * The account's language: a language of its own, which wins over the site
 * language, or the site default, which follows it when an administrator
 * changes it.
 */
export function LanguageForm({ preferences, locales, defaultLocale }: LanguageFormProps) {
  const { t } = useTranslation("settings");
  const { token } = theme.useToken();
  const labelId = useId();
  const inputId = useId();
  const update = useUpdatePreferences();
  const [failure, setFailure] = useState<unknown>(null);
  const [saved, setSaved] = useState(false);
  const options = useMemo(
    () => [
      {
        value: SITE_DEFAULT,
        label: t("language.siteDefault", { name: localeDisplayName(defaultLocale) }),
      },
      ...localeOptions(locales),
    ],
    [defaultLocale, locales, t],
  );
  const value = preferences.localeFollowsDefault ? SITE_DEFAULT : preferences.locale;

  const status = update.isPending ? t("appearance.saving") : saved ? t("appearance.saved") : null;

  return (
    <SettingsSection
      title={t("language.title")}
      description={t("language.description")}
      extra={
        <Typography.Text
          type={update.isPending ? "secondary" : "success"}
          role="status"
          style={{ minHeight: token.lineHeight * token.fontSize }}
        >
          {status}
        </Typography.Text>
      }
      testId="settings-language"
    >
      <Flex vertical gap={token.marginSM}>
        {failure === null ? null : <ErrorAlert error={failure} />}
        <Typography.Text id={labelId} strong>
          {t("language.label")}
        </Typography.Text>
        <Select
          id={inputId}
          aria-labelledby={labelId}
          showSearch={{ optionFilterProp: "label" }}
          virtual={false}
          value={value}
          options={options}
          style={{ width: "100%", maxWidth: 360 }}
          onChange={(next: string) => {
            setFailure(null);
            setSaved(false);
            update.mutate(
              next === SITE_DEFAULT ? { localeFollowsDefault: true } : { locale: next },
              {
                onSuccess: () => {
                  setSaved(true);
                },
                onError: (error) => {
                  setFailure(error);
                },
              },
            );
          }}
        />
      </Flex>
    </SettingsSection>
  );
}
