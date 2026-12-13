import { describe, expect, test } from "vitest";
import { createI18n, formatValue, isolateValue, type NamespaceLoader } from "./i18n";

const load: NamespaceLoader = (_locale, namespace) =>
  Promise.resolve(
    namespace === "common" ? { greeting: "x {{name}} y", count: "{{n}} / {{total}}" } : {},
  );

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

describe("numbers use the locale's own numerals", () => {
  async function count(locale: string, n: unknown, total: unknown, options = {}) {
    const instance = createI18n(load);
    await instance.changeLanguage(locale);
    await instance.loadNamespaces("common");
    return instance.t("count", { n, total, ...options });
  }

  test("unit_raw_numbers_are_formatted_like_the_intl_formatters", async () => {
    for (const locale of ["ar-SA", "fa-IR"]) {
      const format = new Intl.NumberFormat(locale);
      const text = await count(locale, 7, 1234);
      expect(text).toBe(`⁨${format.format(7)}⁩ / ⁨${format.format(1234)}⁩`);
      expect(text).not.toMatch(/[0-9]/);
    }
    expect(await count("en-US", 7, 1234)).toBe("7 / 1,234");
    expect(await count("de-DE", 7, 1234)).toBe("7 / 1.234");
  });

  test("unit_string_values_are_never_reformatted", async () => {
    expect(await count("en-US", "8080", "v1.2.3")).toBe("8080 / v1.2.3");
    expect(await count("ar-SA", "8080", "1 MiB")).toBe("⁨8080⁩ / ⁨1 MiB⁩");
  });

  test("unit_opted_out_values_stay_raw", async () => {
    expect(await count("fa-IR", 7, 12, { interpolation: { escapeValue: false } })).toBe("7 / 12");
  });

  test("unit_format_value_formats_only_finite_numbers", () => {
    expect(formatValue("ar-SA", 3)).toBe(new Intl.NumberFormat("ar-SA").format(3));
    expect(formatValue(undefined, 1000)).toBe("1,000");
    expect(formatValue("en-US", Number.NaN)).toBe("NaN");
    expect(formatValue("en-US", null)).toBe("");
    expect(formatValue("en-US", true)).toBe("true");
  });
});
