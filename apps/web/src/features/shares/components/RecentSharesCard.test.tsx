import { screen } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { describe, expect, test } from "vitest";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { RecentSharesCard } from "./RecentSharesCard";

const STAMP = "2026-12-01T10:00:00Z";

function summary(id: string, name: string | null) {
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
  };
}

async function renderCard() {
  await renderFeature(
    <MemoryRouter>
      <RecentSharesCard />
    </MemoryRouter>,
  );
}

describe("component_recent_shares_card", () => {
  test("each share is a link that opens its details on the Shares page", async () => {
    server.use(
      http.get("*/api/v1/shares", () =>
        HttpResponse.json({
          items: [summary("s1", "Project files"), summary("s2", null)],
          nextCursor: null,
        }),
      ),
    );
    await renderCard();

    const named = await screen.findByRole("link", { name: "Project files" });
    expect(named.getAttribute("href")).toBe("/shares?open=s1");
    // A share without a name is listed by its link alias.
    expect(screen.getByRole("link", { name: "link-s2" }).getAttribute("href")).toBe(
      "/shares?open=s2",
    );
    expect(screen.getByRole("link", { name: /See all/ }).getAttribute("href")).toBe("/shares");
  });

  test("no shares yet leads to My Files", async () => {
    await renderCard();
    expect(await screen.findByText("No shares yet")).toBeDefined();
    expect(screen.getByRole("button", { name: /Go to My Files/ })).toBeDefined();
  });
});
