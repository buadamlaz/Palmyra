import { screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, test } from "vitest";
import { PublicReceivePage } from "../../features/public";
import { bootstrapFixture } from "../../test/bootFixtures";
import { renderRouter } from "../../test/renderRouter";
import { server } from "../../test/server";
import { PublicLayout } from "./PublicLayout";

function receiveLink(layout: "standard" | "hero") {
  server.use(
    http.get("*/api/v1/public/reverse-shares/teslim", () =>
      HttpResponse.json({
        alias: "teslim",
        name: "Wedding photos",
        description: null,
        passwordRequired: false,
        sessionActive: false,
        layout,
        allowedExtensions: null,
        maxFileSizeBytes: null,
        maxFiles: null,
        maxTotalBytes: null,
        filesRemaining: null,
        bytesRemaining: null,
        requireName: false,
        requireEmail: false,
        expiresAt: null,
      }),
    ),
  );
}

async function openReceive(layout: "standard" | "hero") {
  receiveLink(layout);
  await renderRouter(
    [
      {
        element: <PublicLayout />,
        children: [
          {
            path: "/r/:alias",
            element: <PublicReceivePage alias="teslim" onHome={() => undefined} />,
          },
        ],
      },
    ],
    { state: { bootstrap: bootstrapFixture(), me: null }, initialEntries: ["/r/teslim"] },
  );
  return screen.findByTestId("receive-page");
}

describe("public frame", () => {
  test("component_receive_full_background_puts_the_photo_behind_a_glass_card", async () => {
    const card = await openReceive("hero");
    const backdrop = screen.getByTestId("public-backdrop");
    await waitFor(() => {
      expect(backdrop.getAttribute("data-photo")).toBe("shown");
    });
    expect(backdrop.style.backgroundImage).toContain("receive-backdrop");
    // A dark veil over the picture keeps any photo readable.
    expect(backdrop.style.backgroundImage).toContain("linear-gradient");
    expect(card.getAttribute("data-surface")).toBe("glass");
    // The link name is said once: in the card, not again beside it.
    expect(screen.getAllByRole("heading", { name: "Wedding photos" })).toHaveLength(1);
    expect(screen.getByTestId("public-header")).toBeDefined();
    expect(screen.getByTestId("app-footer")).toBeDefined();
  });

  test("component_receive_standard_layout_has_no_photo", async () => {
    const card = await openReceive("standard");
    expect(screen.getByTestId("public-backdrop").getAttribute("data-photo")).toBe("none");
    expect(card.getAttribute("data-surface")).toBe("card");
  });
});
