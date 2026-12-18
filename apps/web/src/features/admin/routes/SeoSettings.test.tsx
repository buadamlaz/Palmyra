import { screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { findDialog, renderAdmin } from "../../../test/renderAdmin";
import { resetSessionHarness, stubMatchMedia } from "../../../test/renderSession";
import { server } from "../../../test/server";
import { coverCrop } from "../components/coverImage";

const COVER = "*/api/v1/admin/branding/cover";
const BUNDLED = "/api/v1/public/branding/cover";
const LOGO_PART = {
  logoMode: "default",
  faviconMode: "default",
  logoUrl: "/api/v1/public/branding/logo",
  faviconUrl: "/api/v1/public/branding/favicon",
};
const DEFAULT = { ...LOGO_PART, coverMode: "default", coverUrl: BUNDLED };
const CUSTOM = { ...LOGO_PART, coverMode: "custom", coverUrl: `${BUNDLED}?v=3f2a9c0d` };

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  resetSessionHarness();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openSeo() {
  const harness = renderAdmin("/admin/settings#seo");
  const form = await screen.findByTestId("settings-seo");
  await within(form).findByLabelText("Title");
  return { ...harness, form };
}

describe("seo settings", () => {
  test("the home page starts open to search engines and shares start closed", async () => {
    const { form } = await openSeo();
    const state = (name: string) =>
      within(form).getByRole("switch", { name }).getAttribute("aria-checked");

    expect(state("Home page: List in search")).toBe("true");
    expect(state("Home page: Follow links")).toBe("true");
    expect(state("Share pages: List in search")).toBe("false");
    expect(state("Share pages: Follow links")).toBe("false");
    expect(within(form).getByRole("button", { name: "Save changes" })).toHaveProperty(
      "disabled",
      true,
    );
  });

  test("only what changed is sent, and listing shares warns first", async () => {
    const { form, state, user } = await openSeo();

    await user.type(within(form).getByLabelText("Title"), "Nova Files");
    await user.clear(within(form).getByLabelText("Description"));
    await user.click(within(form).getByRole("switch", { name: "Share pages: List in search" }));
    expect(within(form).getByRole("alert").textContent).toContain("without a password");
    await user.click(within(form).getByRole("button", { name: "Save changes" }));

    expect(await within(form).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.seo).toEqual([
      { title: "Nova Files", description: "", shareIndex: true },
    ]);
  });

  test("a whole meta tag is refused as a verification code", async () => {
    const { form, state, user } = await openSeo();

    await user.type(within(form).getByLabelText("Google verification code"), "<meta>");
    await user.click(within(form).getByRole("button", { name: "Save changes" }));

    expect(await within(form).findByText("This value isn't valid.")).toBeDefined();
    expect(state.settingsPatches.seo).toBeUndefined();
  });

  test("a measurement ID is saved in capitals and anything else is refused", async () => {
    const { form, state, user } = await openSeo();
    const field = within(form).getByLabelText("Google Analytics measurement ID");
    const save = within(form).getByRole("button", { name: "Save changes" });

    await user.type(field, "GTM-AB12CD");
    await user.click(save);
    expect(await within(form).findByText("This value isn't valid.")).toBeDefined();
    expect(state.settingsPatches.seo).toBeUndefined();

    await user.clear(field);
    await user.type(field, "g-ab12cd34ef");
    await user.click(save);
    expect(await within(form).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.seo).toEqual([{ analyticsId: "G-AB12CD34EF" }]);
  });
});

describe("cover image", () => {
  const panel = () => screen.getByTestId("settings-cover");
  const source = () =>
    within(panel()).getByRole("img", { name: "Current cover image" }).getAttribute("src");

  test("a wide or tall picture is cropped around its centre", () => {
    expect(coverCrop(1200, 630)).toEqual({ x: 0, y: 0, width: 1200, height: 630 });
    expect(coverCrop(2400, 630)).toEqual({ x: 600, y: 0, width: 1200, height: 630 });
    expect(coverCrop(600, 630)).toEqual({ x: 0, y: 157.5, width: 600, height: 315 });
  });

  test("any picture is converted to a cover JPEG, and removing it brings the default back", async () => {
    const { user } = await openSeo();
    let branding: typeof DEFAULT = DEFAULT;
    const uploads: (string | null)[] = [];
    server.use(
      http.get("*/api/v1/admin/settings", () => HttpResponse.json({ branding })),
      http.put(COVER, ({ request }) => {
        uploads.push(request.headers.get("Content-Type"));
        branding = CUSTOM;
        return HttpResponse.json(branding);
      }),
      http.delete(COVER, () => {
        branding = DEFAULT;
        return HttpResponse.json(branding);
      }),
    );
    const drawn: unknown[][] = [];
    vi.stubGlobal("createImageBitmap", () =>
      Promise.resolve({ width: 2400, height: 630, close: () => undefined }),
    );
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
      fillRect: () => undefined,
      drawImage: (...args: unknown[]) => drawn.push(args.slice(1)),
    } as unknown as null);
    vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation((done, type) => {
      done(new Blob([new Uint8Array(64)], { type: type ?? "" }));
    });
    expect(source()).toBe(BUNDLED);
    expect(within(panel()).queryByRole("button", { name: "Remove cover" })).toBeNull();

    await user.upload(
      within(panel()).getByTestId("cover-file"),
      new File([new Uint8Array(9)], "holiday.bmp", { type: "image/bmp" }),
    );

    expect(await within(panel()).findByText("Cover image updated.")).toBeDefined();
    expect(uploads).toEqual(["image/jpeg"]);
    expect(drawn).toEqual([[600, 0, 1200, 630, 0, 0, 1200, 630]]);
    expect(source()).toBe(CUSTOM.coverUrl);

    await user.click(within(panel()).getByRole("button", { name: "Remove cover" }));
    const dialog = await findDialog("Remove the cover image?");
    await user.click(within(dialog).getByRole("button", { name: "Remove cover" }));
    expect(await within(panel()).findByText("Default cover image restored.")).toBeDefined();
    await waitFor(() => {
      expect(source()).toContain(BUNDLED);
    });
  });

  test("a file that is not a picture is refused before anything is sent", async () => {
    const { user } = await openSeo();
    vi.stubGlobal("createImageBitmap", () => Promise.reject(new Error("not an image")));

    await user.upload(
      within(panel()).getByTestId("cover-file"),
      new File([new Uint8Array(9)], "broken.png", { type: "image/png" }),
    );

    const problem = await within(panel()).findByTestId("cover-problem");
    expect(problem.textContent).toContain("couldn't be read");
  });
});
