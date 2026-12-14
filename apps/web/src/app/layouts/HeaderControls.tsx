import { Button, Dropdown, type MenuProps, theme } from "antd";
import { IconDeviceDesktop, IconLanguage, IconMoon, IconSun } from "@tabler/icons-react";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useUpdatePreferences } from "../../features/settings";
import { localeOptions } from "../../shared/format/locale";
import { useBootState } from "../bootstrap/bootState";
import {
  setVisitorLocale,
  setVisitorTheme,
  useVisitorPreferences,
} from "../bootstrap/visitorPreferences";
import { isLocaleCode } from "../i18n/catalog";
import { THEME_PREFERENCES, type ThemePreference, toThemePreference } from "../theme/appearance";
import { useResolvedThemeMode } from "../theme/useResolvedThemeMode";

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

const THEME_ICONS: Record<ThemePreference, typeof IconSun> = {
  light: IconSun,
  dark: IconMoon,
  system: IconDeviceDesktop,
};

function useIconButtonStyle() {
  const { token } = theme.useToken();
  return { width: 40, height: 40, fontSize: 20, color: token.colorTextSecondary };
}

/**
 * Palmr v3's header language switcher: a globe button listing the instance
 * locales. A signed-in user's pick is saved to the account, a visitor's to
 * this browser.
 */
export function LanguageSwitcher() {
  const { t, i18n } = useTranslation("common");
  const { bootstrap, me } = useBootState();
  const visitor = useVisitorPreferences();
  const updatePreferences = useUpdatePreferences();
  const style = useIconButtonStyle();
  const options = useMemo(
    () => localeOptions(bootstrap.supportedLocales.filter(isLocaleCode)),
    [bootstrap.supportedLocales],
  );
  const current = me === null ? (visitor.locale ?? i18n.language) : me.user.locale;
  const items: MenuProps["items"] = options.map((option) => ({
    key: option.value,
    label: <span lang={option.value}>{option.label}</span>,
  }));
  return (
    <Dropdown
      trigger={["click"]}
      placement="bottomRight"
      menu={{
        items,
        selectable: true,
        selectedKeys: [current],
        style: { maxHeight: 360, overflowY: "auto" },
        onClick: ({ key }) => {
          if (key === current || !isLocaleCode(key)) {
            return;
          }
          if (me === null) {
            setVisitorLocale(key);
          } else {
            updatePreferences.mutate({ locale: key });
          }
        },
      }}
    >
      <Button
        type="text"
        shape="circle"
        aria-label={t("header.language")}
        title={t("header.language")}
        icon={<IconLanguage {...ICON} />}
        style={style}
      />
    </Dropdown>
  );
}

/** Palmr v3's mode toggle: light, dark or follow the system (the default). */
export function ThemeToggle() {
  const { t } = useTranslation(["common", "settings"]);
  const { me } = useBootState();
  const visitor = useVisitorPreferences();
  const updatePreferences = useUpdatePreferences();
  const style = useIconButtonStyle();
  const preference = me === null ? visitor.theme : toThemePreference(me.user.theme);
  const mode = useResolvedThemeMode(preference);
  const Current = mode === "dark" ? IconMoon : IconSun;
  const items: MenuProps["items"] = THEME_PREFERENCES.map((option) => {
    const Icon = THEME_ICONS[option];
    return {
      key: option,
      label: t(`settings:appearance.theme.options.${option}`),
      icon: (
        <span className="anticon">
          <Icon {...ICON} />
        </span>
      ),
    };
  });
  return (
    <Dropdown
      trigger={["click"]}
      placement="bottomRight"
      menu={{
        items,
        selectable: true,
        selectedKeys: [preference],
        onClick: ({ key }) => {
          const next = toThemePreference(key);
          if (next === preference) {
            return;
          }
          if (me === null) {
            setVisitorTheme(next);
          } else {
            updatePreferences.mutate({ theme: next });
          }
        },
      }}
    >
      <Button
        type="text"
        shape="circle"
        aria-label={t("common:header.theme")}
        title={t("common:header.theme")}
        icon={<Current {...ICON} />}
        style={style}
      />
    </Dropdown>
  );
}
