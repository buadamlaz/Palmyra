import { describe, expect, test } from "vitest";
import { bootstrapFixture, meFixture } from "../../test/bootFixtures";
import { bootPresentation } from "./presentation";

const visitorOf = (locale: "tr-TR" | null, theme: "light" | "dark" | "system" = "system") => ({
  locale,
  theme,
});

describe("what a visitor sees first", () => {
  const anonymous = { bootstrap: bootstrapFixture({ defaultLocale: "de-DE" }), me: null };

  test("the browser language when Palmyra has it, else the site default", () => {
    expect(bootPresentation(anonymous, ["fr-FR"]).locale).toBe("fr-FR");
    expect(bootPresentation(anonymous, ["xx-YY"]).locale).toBe("de-DE");
    expect(bootPresentation(anonymous, []).locale).toBe("de-DE");
  });

  test("the visitor's own pick wins over the browser; the theme follows the system by default", () => {
    const picked = bootPresentation(anonymous, ["fr-FR"], visitorOf("tr-TR", "dark"));
    expect(picked.locale).toBe("tr-TR");
    expect(picked.appearance.preference).toBe("dark");
    expect(bootPresentation(anonymous, ["fr-FR"]).appearance.preference).toBe("system");
  });

  test("a signed-in user's account preferences win over this browser's", () => {
    const me = meFixture();
    const signedIn = bootPresentation(
      { bootstrap: anonymous.bootstrap, me },
      ["fr-FR"],
      visitorOf("tr-TR", "dark"),
    );
    expect(signedIn.locale).toBe(me.user.locale);
    expect(signedIn.appearance.preference).toBe(me.user.theme);
  });
});
