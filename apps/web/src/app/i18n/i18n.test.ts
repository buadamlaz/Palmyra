import { describe, expect, test } from "vitest";
import { createI18n, isolateValue, type NamespaceLoader } from "./i18n";

const load: NamespaceLoader = (_locale, namespace) =>
  Promise.resolve(namespace === "common" ? { greeting: "x {{name}} y" } : {});

async function translate(locale: string, options: Record<string, unknown> = {}) {
  const instance = createI18n(load);
  await instance.changeLanguage(locale);
  await instance.loadNamespaces("common");
  return instance.t("greeting", { name: "report.pdf", ...options });
}

describe("bidi isolation of interpolated values", () => {
  test("unit_rtl_locales_wrap_values_in_first_strong_isolate", async () => {
    for (const locale of ["ar-SA", "fa-IR", "he-IL"]) {
      expect(await translate(locale)).toBe("x ⁨report.pdf⁩ y");
    }
  });

  test("unit_ltr_locales_leave_values_unchanged_and_unescaped", async () => {
    expect(await translate("en-US", { name: "<b>&'/" })).toBe("x <b>&'/ y");
    expect(await translate("tr-TR")).toBe("x report.pdf y");
  });

  test("unit_values_for_files_or_clipboard_can_opt_out", async () => {
    expect(await translate("he-IL", { interpolation: { escapeValue: false } })).toBe(
      "x report.pdf y",
    );
  });

  test("unit_isolate_value_only_marks_rtl_languages", () => {
    expect(isolateValue("ar-SA", "1")).toBe("⁨1⁩");
    expect(isolateValue("de-DE", "1")).toBe("1");
    expect(isolateValue(undefined, "1")).toBe("1");
  });
});
