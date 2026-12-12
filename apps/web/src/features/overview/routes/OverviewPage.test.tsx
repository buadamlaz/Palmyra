import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, test } from "vitest";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { OverviewPage } from "./OverviewPage";

const USAGE_URL = "*/api/v1/profile/usage";
const OVERVIEW_URL = "*/api/v1/profile/overview";

function overview(overrides: Record<string, number> = {}) {
  return {
    fileCount: 128,
    filesAddedLast7Days: 12,
    folderCount: 9,
    activeShares: 12,
    sharesExpiringSoon: 3,
    shareDownloads: 1284,
    shareViews: 2310,
    activeReceiveLinks: 2,
    receivedFiles: 15,
    receivedLast7Days: 4,
    ...overrides,
  };
}
const GIB = 1024 ** 3;

function usage(usedBytes: number, quotaBytes: number | null) {
  return {
    usedBytes,
    quotaBytes,
    usedBytesExact: true,
    myFilesBytes: usedBytes,
    receivedBytes: 0,
    reservedBytes: 0,
    effectiveMaxFileSizeBytes: null,
  };
}

describe("component_overview_dashboard", () => {
  beforeEach(() => {
    server.use(http.get(OVERVIEW_URL, () => HttpResponse.json(overview())));
  });

  test("shows the v3 title, storage against the quota and the quick-access row", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(2.5 * GIB, 10 * GIB))));
    await renderFeature(
      <MemoryRouter>
        <OverviewPage />
      </MemoryRouter>,
    );

    expect(await screen.findByRole("heading", { level: 1, name: "Overview" })).toBeDefined();
    const card = screen.getByTestId("storage-card");
    expect(within(card).getByRole("heading", { level: 2, name: "Storage usage" })).toBeDefined();
    expect(await within(card).findByText("Total: 10 GiB")).toBeDefined();
    expect(within(card).getByTestId("storage-used").textContent).toBe("2.5 GiB used");
    expect(within(card).getByTestId("storage-available").textContent).toBe("7.5 GiB available");
    expect(within(card).getByRole("progressbar", { name: "Storage usage" })).toBeDefined();
  });

  test("an unlimited quota shows no bar and no available space", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(3 * GIB, null))));
    await renderFeature(
      <MemoryRouter>
        <OverviewPage />
      </MemoryRouter>,
    );

    const card = await screen.findByTestId("storage-card");
    expect(await within(card).findByText("Total: Unlimited")).toBeDefined();
    expect(within(card).getByTestId("storage-used").textContent).toBe("3 GiB used");
    expect(within(card).queryByRole("progressbar")).toBeNull();
    expect(within(card).queryByTestId("storage-available")).toBeNull();
  });

  test("a failed usage load offers a retry that recovers", async () => {
    let fail = true;
    server.use(
      http.get(USAGE_URL, () =>
        fail
          ? HttpResponse.json(
              {
                error: { code: "NOT_FOUND", message: "x", requestId: "req-1", details: {} },
              },
              { status: 404 },
            )
          : HttpResponse.json(usage(1 * GIB, 4 * GIB)),
      ),
    );
    await renderFeature(
      <MemoryRouter>
        <OverviewPage />
      </MemoryRouter>,
    );

    const retry = await screen.findByRole("button", { name: /Try again/ });
    fail = false;
    await userEvent.click(retry);

    await waitFor(() => {
      expect(screen.getByTestId("storage-used").textContent).toBe("1 GiB used");
    });
  });

  test("the quick-access cards lead to files, shares and receive links", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(0, null))));
    await renderFeature(
      <MemoryRouter>
        <OverviewPage />
      </MemoryRouter>,
    );

    const row = await screen.findByTestId("quick-access");
    for (const [key, title, href] of [
      ["files", "My files", "/files"],
      ["shares", "My shares", "/shares"],
      ["receive", "Receive links", "/reverse-shares"],
    ] as const) {
      const card = within(row).getByTestId(`quick-access-${key}`);
      expect(within(card).getByText(title)).toBeDefined();
      expect(card.closest("a")?.getAttribute("href")).toBe(href);
    }
    expect(within(row).queryByText("Coming soon")).toBeNull();
  });

  test("the figures show files, shares, downloads and received files", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(0, null))));
    await renderFeature(
      <MemoryRouter>
        <OverviewPage />
      </MemoryRouter>,
    );

    const files = await screen.findByTestId("stat-files");
    expect(await within(files).findByText("128")).toBeDefined();
    expect(within(files).getByText("12 added this week")).toBeDefined();
    expect(
      within(screen.getByTestId("stat-shares")).getByText("3 expire within 7 days"),
    ).toBeDefined();
    expect(within(screen.getByTestId("stat-downloads")).getByText("1,284")).toBeDefined();
    expect(within(screen.getByTestId("stat-received")).getByText("15")).toBeDefined();
  });

  test("the lists given by the app appear under the quick access", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(0, null))));
    await renderFeature(
      <MemoryRouter>
        <OverviewPage recentFiles={<div>files slot</div>} recentShares={<div>shares slot</div>} />
      </MemoryRouter>,
    );
    expect(await screen.findByText("files slot")).toBeDefined();
    expect(screen.getByText("shares slot")).toBeDefined();
  });
});
