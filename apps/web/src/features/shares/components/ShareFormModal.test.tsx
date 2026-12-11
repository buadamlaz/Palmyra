import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, test, vi } from "vitest";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { ShareFormModal } from "./ShareFormModal";

const STAMP = "2026-12-01T10:00:00Z";

function effective(maxPublicLinkLifetimeDays: number | null = null) {
  return {
    aliasPattern: "^[A-Za-z0-9_-]{3,64}$",
    maxConcurrentTransfers: 3,
    maxFileSizeBytes: null,
    maxPublicLinkLifetimeDays,
    passwordMinLength: 8,
    publicLinkPasswordMinLength: 8,
    quotaBytes: null,
    receivedRetentionMaxDays: null,
    smtpConfigured: false,
    storageProvider: "local",
    trustedDeviceDurationDays: 30,
    trustedDevicesEnabled: true,
    twoFactorRequired: false,
  };
}

function shareDetail(overrides: Record<string, unknown> = {}) {
  return {
    id: "s1",
    alias: "teslim",
    name: "Project files",
    description: null,
    state: "active",
    passwordProtected: false,
    expiresAt: null,
    maxViews: null,
    maxDownloads: null,
    viewCount: 0,
    downloadCount: 0,
    isActive: true,
    showOwner: false,
    itemCount: 2,
    createdAt: STAMP,
    updatedAt: STAMP,
    lastAccessedAt: null,
    items: [],
    ...overrides,
  };
}

const ITEMS = [
  { id: "f1", kind: "file" as const, name: "contract.pdf", sizeBytes: 1024 },
  { id: "d1", kind: "folder" as const, name: "Photos", sizeBytes: 0 },
];

function captureCreate(maxDays: number | null = null) {
  const bodies: Record<string, unknown>[] = [];
  server.use(
    http.get("*/api/v1/settings/effective", () => HttpResponse.json(effective(maxDays))),
    http.post("*/api/v1/shares", async ({ request }) => {
      const body = (await request.json()) as Record<string, unknown>;
      bodies.push(body);
      return HttpResponse.json(
        shareDetail({ passwordProtected: typeof body.password === "string" }),
        { status: 201 },
      );
    }),
  );
  return bodies;
}

describe("ShareFormModal", () => {
  test("component_share_form_creates_an_open_share_without_expiry_and_shows_the_link", async () => {
    const bodies = captureCreate();
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Project files");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    const created = await screen.findByTestId("share-created");
    expect(within(created).getByDisplayValue(/\/s\/teslim$/)).toBeDefined();
    expect(bodies).toHaveLength(1);
    expect(bodies[0]).toMatchObject({
      name: "Project files",
      fileIds: ["f1"],
      folderIds: ["d1"],
      expiresAt: null,
      maxViews: null,
      maxDownloads: null,
    });
    expect(bodies[0]).not.toHaveProperty("password");
  });

  test("component_share_form_password_switch_requires_a_password_and_sends_it", async () => {
    const bodies = captureCreate();
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Secret");
    expect(within(dialog).queryByLabelText("Password")).toBeNull();
    await userEvent.click(within(dialog).getByRole("switch", { name: "Password protection" }));
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    expect(await within(dialog).findByText("Enter a password or generate one.")).toBeDefined();
    expect(bodies).toHaveLength(0);
    await userEvent.click(within(dialog).getByRole("button", { name: "Generate" }));
    const generated = within(dialog).getByLabelText<HTMLInputElement>("Password").value;
    expect(generated).toMatch(/^[A-Za-z2-9]{14}$/);
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    await screen.findByTestId("share-created");
    expect(bodies[0]).toMatchObject({ password: generated });
  });

  test("component_share_form_requires_an_expiry_when_the_administrator_caps_link_lifetime", async () => {
    captureCreate(7);
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    expect(
      await within(dialog).findByText("Your administrator limits links to 7 days."),
    ).toBeDefined();
  });

  test("component_share_form_edit_removes_the_password_when_the_switch_is_turned_off", async () => {
    const calls: string[] = [];
    server.use(
      http.get("*/api/v1/settings/effective", () => HttpResponse.json(effective())),
      http.patch("*/api/v1/shares/s1", () => {
        calls.push("patch");
        return HttpResponse.json(shareDetail({ passwordProtected: true }));
      }),
      http.delete("*/api/v1/shares/s1/password", () => {
        calls.push("delete-password");
        return HttpResponse.json(shareDetail());
      }),
    );
    const onClose = vi.fn();
    await renderFeature(
      <ShareFormModal
        mode="edit"
        share={shareDetail({ passwordProtected: true }) as never}
        onClose={onClose}
      />,
    );
    const dialog = await screen.findByRole("dialog");
    await userEvent.click(within(dialog).getByRole("switch", { name: "Password protection" }));
    await userEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await vi.waitFor(() => {
      expect(onClose).toHaveBeenCalledOnce();
    });
    expect(calls).toEqual(["patch", "delete-password"]);
  });
});
