import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { errorEnvelope } from "../../../test/bootFixtures";
import { findDialog, renderAdmin } from "../../../test/renderAdmin";
import { resetSessionHarness, stubMatchMedia } from "../../../test/renderSession";
import { server } from "../../../test/server";
import { LOGO_MAX_BYTES } from "../api/branding";

const LOGO = "*/api/v1/admin/branding/logo";

interface Upload {
  contentType: string | null;
  bytes: number;
}

const DEFAULT_BRANDING = {
  logoMode: "default",
  faviconMode: "default",
  logoUrl: "/api/v1/public/branding/logo",
  faviconUrl: "/api/v1/public/branding/favicon",
};
const CUSTOM_BRANDING = {
  logoMode: "custom",
  faviconMode: "custom",
  logoUrl: "/api/v1/public/branding/logo?v=3f2a9c0d",
  faviconUrl: "/api/v1/public/branding/favicon?v=3f2a9c0d",
};

function installBranding({
  custom = false,
  failure,
}: { custom?: boolean; failure?: () => Response } = {}) {
  const calls = { uploads: [] as Upload[], resets: 0 };
  let branding = custom ? CUSTOM_BRANDING : DEFAULT_BRANDING;
  server.use(
    http.get("*/api/v1/admin/settings", () => HttpResponse.json({ branding })),
    http.put(LOGO, async ({ request }) => {
      calls.uploads.push({
        contentType: request.headers.get("Content-Type"),
        bytes: (await request.arrayBuffer()).byteLength,
      });
      const failed = failure?.();
      if (failed !== undefined) {
        return failed;
      }
      branding = CUSTOM_BRANDING;
      return HttpResponse.json(branding);
    }),
    http.delete(LOGO, () => {
      calls.resets += 1;
      branding = DEFAULT_BRANDING;
      return HttpResponse.json(branding);
    }),
  );
  return calls;
}

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  resetSessionHarness();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

// Installed after the admin server, so these handlers win.
async function openLogo(options: Parameters<typeof installBranding>[0] = {}) {
  const harness = renderAdmin("/admin/settings#general");
  const calls = installBranding(options);
  await screen.findByTestId("settings-logo");
  return { ...harness, calls };
}

const panel = () => screen.getByTestId("settings-logo");
const fileInput = () => within(panel()).getByTestId<HTMLInputElement>("logo-file");
const preview = () => within(panel()).getByRole("img", { name: "Current logo" });

function png(size: number, type = "image/png", name = "logo.png") {
  return new File([new Uint8Array(size)], name, { type });
}

describe("logo settings", () => {
  test("shows the current logo, the accepted types and the favicon hint", async () => {
    await openLogo();

    await waitFor(() => {
      expect(preview().getAttribute("src")).toBe("/api/v1/public/branding/logo");
    });
    expect(within(panel()).queryByRole("button", { name: "Restore default" })).toBeNull();
    expect(fileInput().getAttribute("accept")).toBe("image/png,image/jpeg,image/webp");
    expect(within(panel()).getByText(/PNG, JPEG or WebP, up to 1 MiB/)).toBeDefined();
    expect(
      within(panel()).getByText("The logo is also used as the favicon in the browser tab."),
    ).toBeDefined();
  });

  test("an accepted image is sent as raw bytes and the preview reloads", async () => {
    const { calls, user } = await openLogo();

    await user.upload(fileInput(), png(2048));

    expect(await within(panel()).findByText("Logo updated.")).toBeDefined();
    expect(calls.uploads).toEqual([{ contentType: "image/png", bytes: 2048 }]);
    await waitFor(() => {
      // The server's version alone: one `v`, never a second one from the tab.
      expect(preview().getAttribute("src")).toBe("/api/v1/public/branding/logo?v=3f2a9c0d");
    });
    expect(within(panel()).getByRole("button", { name: "Restore default" })).toBeDefined();
  });

  test("a file of another type is refused before anything is sent", async () => {
    const { calls } = await openLogo();

    fireEvent.change(fileInput(), {
      target: { files: [png(100, "image/svg+xml", "logo.svg")] },
    });

    expect((await within(panel()).findByTestId("logo-problem")).textContent).toContain(
      "Choose a PNG, JPEG or WebP image.",
    );
    expect(calls.uploads).toEqual([]);
  });

  test("an image over 1 MiB is refused before anything is sent", async () => {
    const { calls, user } = await openLogo();

    await user.upload(fileInput(), png(LOGO_MAX_BYTES + 1));

    expect((await within(panel()).findByTestId("logo-problem")).textContent).toContain(
      "The image is larger than 1 MiB. Choose a smaller file.",
    );
    expect(calls.uploads).toEqual([]);
  });

  test("a rejected upload is reported and the preview is unchanged", async () => {
    const { user } = await openLogo({
      failure: () => errorEnvelope("VALIDATION_ERROR", 422, "req-logo-invalid"),
    });

    await user.upload(fileInput(), png(512));

    expect(await within(panel()).findByRole("alert")).toBeDefined();
    expect(within(panel()).queryByText("Logo updated.")).toBeNull();
    expect(preview().getAttribute("src")).toBe("/api/v1/public/branding/logo");
  });

  test("Restore default asks first, then deletes the custom logo", async () => {
    const { calls, user } = await openLogo({ custom: true });

    await user.click(await within(panel()).findByRole("button", { name: "Restore default" }));
    const dialog = await findDialog("Restore the default logo?");
    expect(calls.resets).toBe(0);
    await user.click(within(dialog).getByRole("button", { name: "Restore default" }));

    expect(await within(panel()).findByText("Default logo restored.")).toBeDefined();
    expect(calls.resets).toBe(1);
    await waitFor(() => {
      expect(within(panel()).queryByRole("button", { name: "Restore default" })).toBeNull();
    });
    // The default has no version of its own; the tab's revision keeps a cached
    // custom logo from showing.
    expect(preview().getAttribute("src")).toMatch(/^\/api\/v1\/public\/branding\/logo\?v=\d+$/);
  });

  test("an image outside 16 to 2048 pixels is refused before anything is sent", async () => {
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.resolve({ width: 4096, height: 512, close: () => undefined })),
    );
    const { calls, user } = await openLogo();

    await user.upload(fileInput(), png(4096));

    expect((await within(panel()).findByTestId("logo-problem")).textContent).toContain(
      "The image is 4,096 × 512 pixels. Each side must be between 16 and 2,048 pixels.",
    );
    expect(calls.uploads).toEqual([]);
  });

  test("an image the browser cannot decode is refused before anything is sent", async () => {
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.reject(new Error("decode"))),
    );
    const { calls, user } = await openLogo();

    await user.upload(fileInput(), png(4096));

    expect((await within(panel()).findByTestId("logo-problem")).textContent).toContain(
      "The image couldn't be read.",
    );
    expect(calls.uploads).toEqual([]);
  });

  test.each([
    [
      "BRANDING_IMAGE_DIMENSIONS_INVALID",
      422,
      { width: 8, height: 8, minPixels: 16, maxPixels: 2048 },
      "The image is 8 × 8 pixels. Each side must be between 16 and 2,048 pixels.",
    ],
    [
      "BRANDING_IMAGE_INVALID",
      422,
      { reason: "type_mismatch", detected: "jpeg" },
      "The file's content (jpeg) doesn't match its type.",
    ],
    ["BRANDING_IMAGE_INVALID", 422, { reason: "unreadable" }, "The image couldn't be read."],
    [
      "BRANDING_IMAGE_TOO_LARGE",
      413,
      { maxBytes: 1024 * 1024 },
      "The image is larger than 1 MiB. Choose a smaller file.",
    ],
    ["UNSUPPORTED_MEDIA_TYPE", 415, {}, "Choose a PNG, JPEG or WebP image."],
  ])("the server's %s rejection reads as a logo problem", async (code, status, details, text) => {
    const { user } = await openLogo({
      failure: () => errorEnvelope(code, status, "req-logo", { details }),
    });

    await user.upload(fileInput(), png(512));

    expect((await within(panel()).findByTestId("logo-problem")).textContent).toContain(text);
  });
});
