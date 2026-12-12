import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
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

  test("component_shares_filter_and_search_narrow_the_list", async () => {
    sharesServer();
    const table = await renderPage();
    await userEvent.click(screen.getByText(/^Active/));
    expect(within(table).queryByText("Old budget")).toBeNull();
    await userEvent.click(screen.getByText(/^All/));
    await userEvent.type(screen.getByRole("searchbox", { name: "Search shares" }), "budget");
    expect(within(table).queryByText("Project files")).toBeNull();
    expect(within(table).getByText("Old budget")).toBeDefined();
  });

  test("component_shares_disable_and_delete_from_the_row_menu", async () => {
    const writes = sharesServer();
    await renderPage();
    await userEvent.click(screen.getByRole("button", { name: "Actions for Project files" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Disable/ }));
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
});
