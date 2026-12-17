import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, test, vi } from "vitest";
import { setPublicUrl } from "../../../shared/api/publicOrigin";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { ShareFormModal } from "./ShareFormModal";

const STAMP = "2026-12-01T10:00:00Z";

function effective(maxPublicLinkLifetimeDays: number | null = null, smtp = false) {
  return {
    aliasPattern: "^[A-Za-z0-9_-]{3,64}$",
    maxConcurrentTransfers: 3,
    maxFileSizeBytes: null,
    maxPublicLinkLifetimeDays,
    passwordMinLength: 8,
    publicLinkPasswordMinLength: 8,
    quotaBytes: null,
    receivedRetentionMaxDays: null,
    smtpConfigured: smtp,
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
    recipients: [],
    ...overrides,
  };
}

const ITEMS = [
  { id: "f1", kind: "file" as const, name: "contract.pdf", sizeBytes: 1024 },
  { id: "d1", kind: "folder" as const, name: "Photos", sizeBytes: 0 },
];

function captureCreate(maxDays: number | null = null, smtp = false) {
  const bodies: Record<string, unknown>[] = [];
  server.use(
    http.get("*/api/v1/settings/effective", () => HttpResponse.json(effective(maxDays, smtp))),
    http.post("*/api/v1/shares", async ({ request }) => {
      const body = (await request.json()) as Record<string, unknown>;
      bodies.push(body);
      return HttpResponse.json(
        shareDetail({
          passwordProtected: typeof body.password === "string",
          recipients: ((body.recipients ?? []) as string[]).map((email, index) => ({
            id: `r${String(index)}`,
            email,
            addedAt: STAMP,
            lastNotifiedAt: STAMP,
            notifyCount: 1,
            lastNotifyState: "pending",
          })),
        }),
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

  test("component_share_form_link_uses_the_configured_public_address", async () => {
    captureCreate();
    setPublicUrl("https://files.example.com");
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Project files");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    const created = await screen.findByTestId("share-created");
    expect(within(created).getByDisplayValue("https://files.example.com/s/teslim")).toBeDefined();
    expect(within(created).queryByDisplayValue(new RegExp(window.location.origin))).toBeNull();
  });

  test("component_share_form_password_switch_requires_a_password_and_sends_it", async () => {
    const bodies = captureCreate();
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Secret");
    expect(within(dialog).queryByLabelText("Password")).toBeNull();
    await userEvent.click(within(dialog).getByText("Password protection", { selector: "strong" }));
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

  test("component_share_form_refuses_invalid_recipients", async () => {
    const bodies = captureCreate(null, true);
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Project files");
    await userEvent.click(within(dialog).getByText("Send by email"));
    const recipients = await within(dialog).findByRole("combobox", { name: "Send by email" });
    await userEvent.type(recipients, "not-an-address,");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    expect(
      await within(dialog).findByText("One or more addresses are not valid (shown in red)."),
    ).toBeDefined();
    expect(bodies).toHaveLength(0);
  });

  test("component_share_form_sends_valid_recipients_once_each", async () => {
    const bodies = captureCreate(null, true);
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Project files");
    await userEvent.click(within(dialog).getByText("Send by email"));
    const recipients = await within(dialog).findByRole("combobox", { name: "Send by email" });
    await userEvent.type(recipients, "ali@example.test, Ali@Example.test,veli@example.test,");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    const created = await screen.findByTestId("share-created");
    expect(bodies[0]).toMatchObject({ recipients: ["ali@example.test", "veli@example.test"] });
    expect(within(created).getByText("Sent by email · 2")).toBeDefined();
  });

  test("component_share_form_keeps_recipients_off_without_smtp", async () => {
    const bodies = captureCreate();
    await renderFeature(<ShareFormModal mode="create" items={ITEMS} onClose={vi.fn()} />);
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText("Email is not set up on this server.")).toBeDefined();
    await userEvent.type(within(dialog).getByLabelText("Share name"), "Project files");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create share" }));
    await screen.findByTestId("share-created");
    expect(bodies[0]).not.toHaveProperty("recipients");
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
    await userEvent.click(within(dialog).getByText("Password protection", { selector: "strong" }));
    await userEvent.click(within(dialog).getByRole("switch", { name: "Password protection" }));
    await userEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await vi.waitFor(() => {
      expect(onClose).toHaveBeenCalledOnce();
    });
    expect(calls).toEqual(["patch", "delete-password"]);
  });
});
