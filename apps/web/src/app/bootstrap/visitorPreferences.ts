import { useSyncExternalStore } from "react";
import { isLocaleCode, type LocaleCode } from "../i18n/catalog";
import { type ThemePreference, toThemePreference } from "../theme/appearance";

/**
 * A visitor without an account still picks a language and a theme on the
 * public pages. The choice stays in this browser only (never sent anywhere);
 * a signed-in user's account preferences win over it.
 */
export interface VisitorPreferences {
  locale: LocaleCode | null;
  theme: ThemePreference;
}

const LOCALE_KEY = "palmyra.visitor.locale";
const THEME_KEY = "palmyra.visitor.theme";
const CHANGE = "palmyra:visitor-preferences";

function storage(): Storage | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    // Storage can be blocked (private modes, policies): the choice then lasts the page.
    return null;
  }
}

let memory: VisitorPreferences = { locale: null, theme: "system" };
let snapshot: VisitorPreferences | null = null;

function read(): VisitorPreferences {
  const store = storage();
  if (store === null) {
    return memory;
  }
  try {
    const locale = store.getItem(LOCALE_KEY);
    return {
      locale: isLocaleCode(locale) ? locale : null,
      theme: toThemePreference(store.getItem(THEME_KEY) ?? "system"),
    };
  } catch {
    return memory;
  }
}

function current(): VisitorPreferences {
  const next = read();
  if (snapshot?.locale !== next.locale || snapshot.theme !== next.theme) {
    snapshot = next;
  }
  return snapshot;
}

function write(key: string, value: string): void {
  const store = storage();
  try {
    store?.setItem(key, value);
  } catch {
    // Quota or policy: keep it for this page only.
  }
}

export function setVisitorLocale(locale: LocaleCode): void {
  memory = { ...memory, locale };
  write(LOCALE_KEY, locale);
  window.dispatchEvent(new Event(CHANGE));
}

export function setVisitorTheme(theme: ThemePreference): void {
  memory = { ...memory, theme };
  write(THEME_KEY, theme);
  window.dispatchEvent(new Event(CHANGE));
}

function subscribe(onChange: () => void): () => void {
  window.addEventListener(CHANGE, onChange);
  // Another tab of the same site changed it.
  window.addEventListener("storage", onChange);
  return () => {
    window.removeEventListener(CHANGE, onChange);
    window.removeEventListener("storage", onChange);
  };
}

const SERVER: VisitorPreferences = { locale: null, theme: "system" };

export function useVisitorPreferences(): VisitorPreferences {
  return useSyncExternalStore(subscribe, current, () => SERVER);
}

/** Tests start from a clean browser. */
export function resetVisitorPreferences(): void {
  memory = { locale: null, theme: "system" };
  snapshot = null;
  const store = storage();
  try {
    store?.removeItem(LOCALE_KEY);
    store?.removeItem(THEME_KEY);
  } catch {
    // Nothing stored.
  }
}
