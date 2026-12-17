import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter, useLocation } from "react-router";
import { describe, expect, test, vi } from "vitest";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { SharesPage } from "./SharesPage";

const STAMP = "2026-12-01T10:00:00Z";

function summary(id: string, name: string, overrides: Record<string, unknown> = {}) {
  return {
    id,
    alias: `link-${id}`,
    name,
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
    itemCount: 1,
    createdAt: STAMP,
    updatedAt: STAMP,
    lastAccessedAt: null,
    ...overrides,
  };
}

function sharesServer() {
  const writes: string[] = [];
  const shares = [
    summary("s1", "Project files", { passwordProtected: true, maxDownloads: 20, downloadCount: 4 }),
    summary("s2", "Old budget", { state: "expired", isActive: true }),
  ];
  server.use(
    http.get("*/api/v1/shares", () =>
      HttpResponse.json({ items: shares, nextCursor: null, totalCount: shares.length }),
    ),
    http.patch("*/api/v1/shares/:id", async ({ params, request }) => {
      writes.push(`patch ${String(params.id)} ${JSON.stringify(await request.json())}`);
      return HttpResponse.json({ ...shares[0], items: [], recipients: [] });
    }),
    http.delete("*/api/v1/shares/:id", ({ params }) => {
      writes.push(`delete ${String(params.id)}`);
      return new HttpResponse(null, { status: 204 });
    }),
  );
  return writes;
}

// A Segmented option is clicked through its label: the radio inside is hidden.
function filterOption(name: RegExp): HTMLElement {
  const label = screen.getByRole("radio", { name }).closest("label");
  if (label === null) {
    throw new Error("filter option without a label");
  }
  return label;
}

async function renderPage(onCreate = vi.fn()) {
  await renderFeature(
    <MemoryRouter>
      <SharesPage header={(actions) => <div>{actions}</div>} onCreate={onCreate} />
    </MemoryRouter>,
  );
  return screen.findByTestId("shares-table");
}

describe("SharesPage", () => {
  test("component_shares_lists_shares_with_link_and_state", async () => {
    sharesServer();
    const table = await renderPage();
    const first = within(table).getByText("Project files").closest("tr");
    expect(first).not.toBeNull();
    const row = within(first as HTMLElement);
    expect(row.getByText("/s/link-s1")).toBeDefined();
    expect(row.getByText("No expiry")).toBeDefined();
    const second = within(within(table).getByText("Old budget").closest("tr") as HTMLElement);
    expect(second.getByText("Expired")).toBeDefined();
  });

  test("component_shares_status_names_the_state_and_time_left_separately", async () => {
    sharesServer();
    const table = await renderPage();
    const row = within(within(table).getByText("Project files").closest("tr") as HTMLElement);
    expect(row.getByText("Active").closest(".ant-tag")).not.toBeNull();
    expect(row.getByText("No expiry").closest(".ant-tag")).toBeNull();
    const ended = within(within(table).getByText("Old budget").closest("tr") as HTMLElement);
    expect(ended.queryByText("Active")).toBeNull();
    expect(ended.queryByText("No expiry")).toBeNull();
  });

  test("component_shares_every_filter_shows_its_count", async () => {
    sharesServer();
    await renderPage();
    for (const name of ["All · 2", "Active · 1", "Ended · 1"]) {
      expect(screen.getByRole("radio", { name })).toBeDefined();
    }
  });

  test("component_shares_names_are_isolated_in_a_right_to_left_language", async () => {
    sharesServer();
    await renderFeature(
      <MemoryRouter>
        <SharesPage header={(actions) => <div>{actions}</div>} onCreate={vi.fn()} />
      </MemoryRouter>,
      { locale: "ar-SA" },
    );
    const table = await screen.findByTestId("shares-table");
    expect(within(table).getByText("Project files").tagName).toBe("BDI");
  });

  test("component_shares_filter_and_search_narrow_the_list", async () => {
    sharesServer();
    const table = await renderPage();
    await userEvent.click(filterOption(/^Active ·/));
    expect(within(table).queryByText("Old budget")).toBeNull();
    await userEvent.click(filterOption(/^All ·/));
    await userEvent.type(screen.getByRole("searchbox", { name: "Search shares" }), "budget");
    expect(within(table).queryByText("Project files")).toBeNull();
    expect(within(table).getByText("Old budget")).toBeDefined();
  });

  test("component_shares_disable_and_delete_from_the_row_menu", async () => {
    const writes = sharesServer();
    await renderPage();
    await userEvent.click(screen.getByRole("button", { name: "Actions for Project files" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Pause/ }));
    await waitFor(() => {
      expect(writes).toContain('patch s1 {"isActive":false}');
    });
    await userEvent.click(screen.getByRole("button", { name: "Actions for Old budget" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Delete/ }));
    const confirm = await screen.findByRole("dialog");
    await userEvent.click(within(confirm).getByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(writes).toContain("delete s2");
    });
  });

  test("component_shares_empty_state_leads_to_creating_a_share", async () => {
    server.use(
      http.get("*/api/v1/shares", () =>
        HttpResponse.json({ items: [], nextCursor: null, totalCount: 0 }),
      ),
    );
    const onCreate = vi.fn();
    await renderFeature(
      <MemoryRouter>
        <SharesPage header={() => null} onCreate={onCreate} />
      </MemoryRouter>,
    );
    expect(await screen.findByText("No shares yet")).toBeDefined();
    await userEvent.click(screen.getByRole("button", { name: "Create share" }));
    expect(onCreate).toHaveBeenCalledOnce();
  });

  test("component_shares_open_param_opens_the_details_and_closing_clears_it", async () => {
    sharesServer();
    server.use(
      http.get("*/api/v1/shares/:id", ({ params }) =>
        HttpResponse.json({
          ...summary(String(params.id), "Project files"),
          items: [],
          recipients: [],
        }),
      ),
    );
    const seen: string[] = [];
    function Location() {
      seen.push(useLocation().search);
      return null;
    }
    await renderFeature(
      <MemoryRouter initialEntries={["/shares?open=s1"]}>
        <Location />
        <SharesPage header={() => null} onCreate={vi.fn()} />
      </MemoryRouter>,
    );

    const details = await screen.findByTestId("share-details");
    expect(within(details).getByText(/link-s1/)).toBeDefined();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(seen.at(-1)).toBe("");
    });
  });

  test("component_shares_details_without_link_mail_explain_it_and_offer_no_sending", async () => {
    sharesServer();
    server.use(
      http.get("*/api/v1/settings/effective", () =>
        HttpResponse.json({
          aliasPattern: "^[A-Za-z0-9_-]{3,64}$",
          linkMailEnabled: false,
          maxConcurrentTransfers: 3,
          maxFileSizeBytes: null,
          maxPublicLinkLifetimeDays: null,
          reverseShareDefaultMaxTotalBytes: null,
          passwordMinLength: 8,
          publicLinkPasswordMinLength: 8,
          quotaBytes: null,
          receivedRetentionMaxDays: null,
          smtpConfigured: true,
          storageProvider: "local",
          trustedDeviceDurationDays: 30,
          trustedDevicesEnabled: true,
          twoFactorRequired: false,
        }),
      ),
      http.get("*/api/v1/shares/:id", ({ params }) =>
        HttpResponse.json({
          ...summary(String(params.id), "Project files"),
          items: [],
          recipients: [
            {
              id: "r1",
              email: "ayse@example.test",
              addedAt: STAMP,
              lastNotifiedAt: null,
              lastNotifyState: null,
              notifyCount: 0,
            },
          ],
        }),
      ),
    );
    await renderFeature(
      <MemoryRouter initialEntries={["/shares?open=s1"]}>
        <SharesPage header={() => null} onCreate={vi.fn()} />
      </MemoryRouter>,
    );

    const panel = await screen.findByTestId("link-mail");
    await userEvent.click(within(panel).getByText("Sent by email"));
    expect(
      await within(panel).findByText(
        "Sending links by email is turned off on this server. Share the link another way.",
      ),
    ).toBeDefined();
    expect(within(panel).queryByLabelText("Email addresses")).toBeNull();
    expect(within(panel).getByRole("button", { name: /Send again/ })).toHaveProperty(
      "disabled",
      true,
    );
    // Added during the address's cooldown: nothing was queued for it.
    expect(
      within(panel).getByText("Not sent: this address was emailed recently. Send again later."),
    ).toBeDefined();
  });
});
