import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { describe, expect, test } from "vitest";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { OverviewPage } from "./OverviewPage";

const USAGE_URL = "*/api/v1/profile/usage";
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

  test("My files links to its page; the others stay inert until their pages exist", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(0, null))));
    const { view } = await renderFeature(
      <MemoryRouter>
        <OverviewPage />
      </MemoryRouter>,
    );

    const row = await screen.findByTestId("quick-access");
    const files = within(row).getByTestId("quick-access-files");
    expect(within(files).getByText("My files")).toBeDefined();
    expect(within(files).queryByText("Coming soon")).toBeNull();
    expect(files.closest("a")?.getAttribute("href")).toBe("/files");
    for (const [key, title] of [
      ["shares", "My shares"],
      ["receive", "Receive links"],
    ] as const) {
      const card = within(row).getByTestId(`quick-access-${key}`);
      expect(within(card).getByText(title)).toBeDefined();
      expect(within(card).getByText("Coming soon")).toBeDefined();
      expect(card.getAttribute("aria-disabled")).toBe("true");
    }
    expect(view.container.querySelectorAll("a")).toHaveLength(1);
  });
});
