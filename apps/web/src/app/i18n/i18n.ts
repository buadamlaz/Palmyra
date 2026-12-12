import i18next, { type BackendModule, type i18n as I18n, type ResourceKey } from "i18next";
import {
  EAGER_NAMESPACES,
  FALLBACK_LOCALE,
  type LocaleCode,
  RTL_LOCALES,
  SUPPORTED_LOCALES,
} from "./catalog";

export type NamespaceLoader = (locale: string, namespace: string) => Promise<ResourceKey>;

const NAMESPACE_MODULES = import.meta.glob<ResourceKey>("./locales/*/*.json", {
  import: "default",
});

export const loadNamespace: NamespaceLoader = async (locale, namespace) => {
  const load = NAMESPACE_MODULES[`./locales/${locale}/${namespace}.json`];
  if (!load) {
    throw new Error(`No "${namespace}" namespace for locale ${locale}`);
  }
  return load();
};

const FIRST_STRONG_ISOLATE = "\u2068";
const POP_DIRECTIONAL_ISOLATE = "\u2069";

/**
 * Interpolated values (names, file names, addresses, numbers) keep their own
 * direction inside right-to-left sentences: in ar-SA, fa-IR and he-IL each value
 * is wrapped in FSI…PDI. Left-to-right languages get the value unchanged. React
 * escapes markup itself, so this is the only "escaping" i18next does. A caller
 * that puts the result somewhere the marks must not go (a file, the clipboard,
 * an input value) passes `interpolation: { escapeValue: false }`.
 */
export function isolateValue(language: string | undefined, value: string): string {
  return language !== undefined && RTL_LOCALES.has(language as LocaleCode)
    ? `${FIRST_STRONG_ISOLATE}${value}${POP_DIRECTIONAL_ISOLATE}`
    : value;
}

function namespaceBackend(load: NamespaceLoader): BackendModule {
  return {
    type: "backend",
    init: () => undefined,
    read: (language, namespace, callback) => {
      load(language, namespace).then(
        (resources) => {
          callback(null, resources);
        },
        (error: unknown) => {
          callback(error instanceof Error ? error : new Error(String(error)), false);
        },
      );
    },
  };
}

export function createI18n(load: NamespaceLoader = loadNamespace): I18n {
  const instance = i18next.createInstance();
  void instance.use(namespaceBackend(load)).init({
    initAsync: false,
    fallbackLng: [FALLBACK_LOCALE],
    supportedLngs: [...SUPPORTED_LOCALES],
    nonExplicitSupportedLngs: false,
    load: "currentOnly",
    ns: [],
    defaultNS: "common",
    fallbackNS: false,
    partialBundledLanguages: true,
    returnNull: false,
    interpolation: {
      escapeValue: true,
      escape: (value: string) =>
        isolateValue(instance.resolvedLanguage ?? instance.language, value),
    },
    react: { useSuspense: true },
  });
  return instance;
}

export async function preloadEagerNamespaces(
  instance: I18n,
  locale: LocaleCode,
  load: NamespaceLoader = loadNamespace,
): Promise<void> {
  const locales = locale === FALLBACK_LOCALE ? [locale] : [locale, FALLBACK_LOCALE];
  const pending = locales.flatMap((code) =>
    EAGER_NAMESPACES.filter((namespace) => !instance.hasResourceBundle(code, namespace)).map(
      async (namespace) => {
        instance.addResourceBundle(code, namespace, await load(code, namespace), true, true);
      },
    ),
  );
  await Promise.all(pending);
}
