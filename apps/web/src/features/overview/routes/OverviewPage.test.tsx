import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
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
    await renderFeature(<OverviewPage />);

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
    await renderFeature(<OverviewPage />);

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
    await renderFeature(<OverviewPage />);

    const retry = await screen.findByRole("button", { name: /Try again/ });
    fail = false;
    await userEvent.click(retry);

    await waitFor(() => {
      expect(screen.getByTestId("storage-used").textContent).toBe("1 GiB used");
    });
  });

  test("quick-access cards stay inert until their pages exist", async () => {
    server.use(http.get(USAGE_URL, () => HttpResponse.json(usage(0, null))));
    const { view } = await renderFeature(<OverviewPage />);

    const row = await screen.findByTestId("quick-access");
    for (const [key, title] of [
      ["files", "My files"],
      ["shares", "My shares"],
      ["receive", "Receive links"],
    ] as const) {
      const card = within(row).getByTestId(`quick-access-${key}`);
      expect(within(card).getByText(title)).toBeDefined();
      expect(within(card).getByText("Coming soon")).toBeDefined();
      expect(card.getAttribute("aria-disabled")).toBe("true");
    }
    expect(view.container.querySelectorAll("a")).toHaveLength(0);
  });
});
