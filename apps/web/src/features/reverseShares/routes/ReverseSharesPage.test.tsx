import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, test, vi } from "vitest";
import { setPublicUrl } from "../../../shared/api/publicOrigin";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { must } from "../../../test/must";
import { receiveUrl } from "../api/api";
import { ReverseSharesPage } from "./ReverseSharesPage";

const STAMP = "2026-12-01T10:00:00Z";
const GIB = 1024 ** 3;

function link(id: string, name: string, overrides: Record<string, unknown> = {}) {
  return {
    id,
    alias: `in-${id}`,
    name,
    description: null,
    state: "active",
    isActive: true,
    passwordProtected: false,
    expiresAt: null,
    maxFiles: null,
    maxFileSizeBytes: null,
    maxTotalBytes: GIB,
    allowedExtensions: null,
    nameField: "optional",
    emailField: "optional",
    descriptionField: "optional",
    layout: "standard",
    notifyOwner: false,
    fileCount: 0,
    totalBytes: 0,
    createdAt: STAMP,
    updatedAt: STAMP,
    ...overrides,
  };
}

function effective(smtp = false) {
  return {
    aliasPattern: "^[A-Za-z0-9_-]{3,64}$",
    maxConcurrentTransfers: 3,
    maxFileSizeBytes: null,
    maxPublicLinkLifetimeDays: null,
    reverseShareDefaultMaxTotalBytes: GIB,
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

function receiveServer(
  links = [link("r1", "Wedding photos", { fileCount: 2, totalBytes: 4096 })],
  smtp = false,
) {
  const writes: { method: string; path: string; body: unknown }[] = [];
  const invites: Record<string, unknown>[] = [];
  server.use(
    http.get("*/api/v1/settings/effective", () => HttpResponse.json(effective(smtp))),
    http.get("*/api/v1/reverse-shares/:id/invites", () => HttpResponse.json(invites)),
    http.post("*/api/v1/reverse-shares/:id/invites", async ({ params, request }) => {
      const body = (await request.json()) as { emails: string[] };
      writes.push({ method: "post", path: `/reverse-shares/${String(params.id)}/invites`, body });
      for (const email of body.emails) {
        invites.push({
          id: `i${String(invites.length + 1)}`,
          email,
          invitedAt: STAMP,
          lastSentAt: STAMP,
          sendCount: 1,
          lastSendState: "pending",
        });
      }
      return HttpResponse.json(invites);
    }),
    http.get("*/api/v1/reverse-shares", () =>
      HttpResponse.json({ items: links, nextCursor: null }),
    ),
    http.get("*/api/v1/reverse-shares/:id", ({ params }) =>
      HttpResponse.json(links.find((item) => item.id === params.id) ?? links[0]),
    ),
    http.get("*/api/v1/reverse-shares/:id/files", () =>
      HttpResponse.json([
        {
          id: "f1",
          name: "ceremony.jpg",
          description: "From the back row",
          sizeBytes: 2048,
          contentType: "image/jpeg",
          uploaderName: "Ayşe",
          uploaderEmail: "ayse@example.test",
          receivedAt: STAMP,
        },
      ]),
    ),
    http.post("*/api/v1/reverse-shares", async ({ request }) => {
      const body = await request.json();
      writes.push({ method: "post", path: "/reverse-shares", body });
      return HttpResponse.json(link("r9", "Project documents", { alias: "proje" }), {
        status: 201,
      });
    }),
    http.post("*/api/v1/received-files/:id/move", async ({ params, request }) => {
      writes.push({
        method: "post",
        path: `/received-files/${String(params.id)}/move`,
        body: await request.json(),
      });
      return HttpResponse.json({
        fileId: "x1",
        name: "ceremony.jpg",
        folderId: null,
        sizeBytes: 2048,
        renamedTo: null,
      });
    }),
    http.post("*/api/v1/reverse-shares/:id/received/move", async ({ params, request }) => {
      writes.push({
        method: "post",
        path: `/reverse-shares/${String(params.id)}/received/move`,
        body: await request.json(),
      });
      return HttpResponse.json({ moved: 1, renamed: 0 });
    }),
  );
  return writes;
}

async function renderPage() {
  await renderFeature(<ReverseSharesPage header={(actions) => <div>{actions}</div>} />);
}

describe("ReverseSharesPage", () => {
  test("component_receive_lists_links_with_counts", async () => {
    receiveServer();
    await renderPage();
    const table = await screen.findByTestId("receive-table");
    const row = within(within(table).getByText("Wedding photos").closest("tr") as HTMLElement);
    expect(row.getByText("/r/in-r1")).toBeDefined();
    expect(row.getByText("No expiry")).toBeDefined();
    expect(row.getByText("Active").closest(".ant-tag")).not.toBeNull();
    expect(row.getByText("No expiry").closest(".ant-tag")).toBeNull();
  });

  test("component_receive_every_filter_shows_its_count", async () => {
    receiveServer([
      link("r1", "Wedding photos"),
      link("r2", "Old contest", { state: "expired" }),
      link("r3", "Paused", { state: "inactive", isActive: false }),
    ]);
    await renderPage();
    await screen.findByTestId("receive-table");
    for (const name of ["All · 3", "Active · 1", "Ended · 2"]) {
      expect(screen.getByRole("radio", { name })).toBeDefined();
    }
  });

  test("component_receive_create_sends_the_default_total_limit_and_shows_the_qr", async () => {
    const writes = receiveServer();
    await renderPage();
    await screen.findByTestId("receive-table");
    await userEvent.click(screen.getByRole("button", { name: "Create receive link" }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Link name"), "Project documents");
    await userEvent.click(within(dialog).getByText("Limits"));
    await waitFor(() => {
      expect(within(dialog).getByLabelText("Total upload limit")).toHaveProperty("value", "1");
    });
    await userEvent.click(within(dialog).getByText("Allowed file types"));
    await userEvent.click(within(dialog).getByRole("checkbox", { name: /Documents/ }));
    await userEvent.click(within(dialog).getByRole("button", { name: "Create link" }));
    await screen.findByTestId("receive-created");
    const body = writes[0]?.body as Record<string, unknown>;
    expect(body.name).toBe("Project documents");
    expect(body.maxTotalBytes).toBe(GIB);
    expect(body.maxFiles).toBeNull();
    expect(body.allowedExtensions).toContain("rar");
    expect(body.allowedExtensions).not.toContain("jpg");
    expect(body.notifyOwner).toBe(false);
    expect(body).not.toHaveProperty("password");
  });

  test("component_receive_created_link_uses_the_configured_public_address", async () => {
    receiveServer();
    setPublicUrl("https://files.example.com");
    await renderPage();
    await screen.findByTestId("receive-table");
    await userEvent.click(screen.getByRole("button", { name: "Create receive link" }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Link name"), "Project documents");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create link" }));
    const created = await screen.findByTestId("receive-created");
    expect(
      within(created).getByDisplayValue(/^https:\/\/files\.example\.com\/r\/[^/]+$/),
    ).toBeDefined();
  });

  test("component_receive_open_page_stays_on_this_address_and_copy_uses_the_public_one", async () => {
    receiveServer();
    setPublicUrl("https://files.example.com");
    const opened = vi.spyOn(window, "open").mockImplementation(() => null);
    try {
      await renderPage();
      await screen.findByTestId("receive-table");
      await userEvent.click(screen.getByRole("button", { name: "Actions for Wedding photos" }));
      await userEvent.click(await screen.findByRole("menuitem", { name: /Open upload page/ }));
      expect(opened).toHaveBeenCalledWith(
        `${window.location.origin}/r/in-r1`,
        "_blank",
        "noopener",
      );
      expect(receiveUrl("in-r1")).toBe("https://files.example.com/r/in-r1");
    } finally {
      opened.mockRestore();
      setPublicUrl(null);
    }
  });

  test("component_receive_warns_when_public_and_unlimited", async () => {
    receiveServer();
    await renderPage();
    await screen.findByTestId("receive-table");
    await userEvent.click(screen.getByRole("button", { name: "Create receive link" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).queryByText(/without a password and without a total limit/)).toBeNull();
    await userEvent.click(within(dialog).getByText("Limits"));
    await userEvent.clear(within(dialog).getByLabelText("Total upload limit"));
    expect(
      await within(dialog).findByText(/without a password and without a total limit/),
    ).toBeDefined();
  });

  test("component_receive_rejects_a_password_without_digits", async () => {
    const writes = receiveServer();
    await renderPage();
    await screen.findByTestId("receive-table");
    await userEvent.click(screen.getByRole("button", { name: "Create receive link" }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Link name"), "Secret drop");
    await userEvent.click(within(dialog).getByText("Password protection"));
    await userEvent.click(
      within(dialog).getByRole("switch", { name: "Ask uploaders for a password" }),
    );
    await userEvent.type(within(dialog).getByLabelText("Password"), "onlyletters");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create link" }));
    expect(await within(dialog).findByText("Use at least one letter and one digit.")).toBeDefined();
    expect(writes).toHaveLength(0);
  });

  test("component_receive_details_list_received_files_and_move_them", async () => {
    const writes = receiveServer();
    await renderPage();
    const table = await screen.findByTestId("receive-table");
    await userEvent.click(within(table).getByText("Wedding photos"));
    const files = await screen.findByTestId("received-table");
    expect(await within(files).findByText("ceremony.jpg")).toBeDefined();
    expect(within(files).getByText("From the back row")).toBeDefined();
    // The received date stays on one line, as every date in a table.
    const received = must(files.querySelector(`time[datetime="${STAMP}"]`));
    expect(received.parentElement?.style.whiteSpace).toBe("nowrap");
    await userEvent.click(
      within(files).getByRole("button", { name: "Move ceremony.jpg to My Files" }),
    );
    await waitFor(() => {
      expect(writes).toContainEqual({
        method: "post",
        path: "/received-files/f1/move",
        body: { folderId: null },
      });
    });
    expect(await screen.findByText("ceremony.jpg is now in My Files.")).toBeDefined();
  });

  test("component_receive_details_move_all_to_my_files", async () => {
    const writes = receiveServer();
    await renderPage();
    const table = await screen.findByTestId("receive-table");
    await userEvent.click(within(table).getByText("Wedding photos"));
    const files = await screen.findByTestId("received-table");
    expect(await within(files).findByText("ceremony.jpg")).toBeDefined();
    await userEvent.click(screen.getByRole("button", { name: "Move all" }));
    await waitFor(() => {
      expect(
        writes.some((write) => /^\/reverse-shares\/.+\/received\/move$/.test(write.path)),
      ).toBe(true);
    });
    expect(await screen.findByText("The files are now in My Files.")).toBeDefined();
  });

  test("component_receive_details_invite_by_email", async () => {
    const writes = receiveServer(undefined, true);
    await renderPage();
    const table = await screen.findByTestId("receive-table");
    await userEvent.click(within(table).getByText("Wedding photos"));
    const panel = await screen.findByTestId("link-mail");
    await userEvent.click(within(panel).getByText("Invited by email"));
    expect(within(panel).getByText("Not sent to anyone yet.")).toBeDefined();
    await userEvent.type(
      within(panel).getByRole("combobox", { name: "Email addresses" }),
      "guest@example.test,",
    );
    await userEvent.click(within(panel).getByRole("button", { name: /Send/ }));
    await waitFor(() => {
      expect(writes).toContainEqual({
        method: "post",
        path: "/reverse-shares/r1/invites",
        body: { emails: ["guest@example.test"] },
      });
    });
    expect(await within(panel).findByText("guest@example.test")).toBeDefined();
    expect(within(panel).getByText("Queued")).toBeDefined();
  });

  test("component_receive_details_explain_missing_smtp", async () => {
    receiveServer();
    await renderPage();
    const table = await screen.findByTestId("receive-table");
    await userEvent.click(within(table).getByText("Wedding photos"));
    const panel = await screen.findByTestId("link-mail");
    await userEvent.click(within(panel).getByText("Invited by email"));
    expect(within(panel).getByText(/Email is not set up on this server/)).toBeDefined();
    expect(within(panel).queryByRole("button", { name: /^Send$/ })).toBeNull();
  });
});
