import type { LocaleCode } from "../i18n/catalog";
import { resolveLocale } from "../i18n/resolveLocale";
import { type Appearance, toAccentKey, toThemePreference } from "../theme/appearance";
import type { BootState } from "./bootState";
import type { VisitorPreferences } from "./visitorPreferences";

export interface BootPresentation {
  locale: LocaleCode;
  appearance: Appearance;
}

/**
 * Language: the account's, else the visitor's own pick, else the browser's
 * when Palmyra has it, else the instance default. Theme: the account's, else
 * the visitor's pick (system by default).
 */
export function bootPresentation(
  { bootstrap, me }: BootState,
  browserLanguages: readonly string[],
  visitor: VisitorPreferences = { locale: null, theme: "system" },
): BootPresentation {
  return {
    locale: resolveLocale({
      authenticatedLocale: me?.user.locale ?? null,
      visitorLocale: me === null ? visitor.locale : null,
      browserLanguages,
      instanceDefault: bootstrap.defaultLocale,
    }),
    appearance: {
      preference: toThemePreference(me?.user.theme ?? visitor.theme),
      accent: toAccentKey(me?.user.accent ?? "default"),
      primaryColor: bootstrap.primaryColor,
    },
  };
}
