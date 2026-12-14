import { renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { I18nextProvider } from "react-i18next";
import { describe, expect, test } from "vitest";
import { loadedI18n } from "../../test/renderRouter";
import { useJoinedPath } from "./UserText";

async function joinedIn(locale: Parameters<typeof loadedI18n>[0], names: string[]) {
  const i18n = await loadedI18n(locale);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <I18nextProvider i18n={i18n}>{children}</I18nextProvider>
  );
  const { result } = renderHook(() => useJoinedPath(), { wrapper });
  return result.current(names);
}

describe("useJoinedPath", () => {
  test("left-to-right languages join the names as they are", async () => {
    expect(await joinedIn("en-US", ["Files", "photo (1)"])).toBe("Files / photo (1)");
  });

  test("right-to-left languages isolate every name between the separators", async () => {
    for (const locale of ["ar-SA", "fa-IR", "he-IL"] as const) {
      expect(await joinedIn(locale, ["Files", "photo (1)"])).toBe(
        "\u2068Files\u2069 / \u2068photo (1)\u2069",
      );
    }
  });
});
