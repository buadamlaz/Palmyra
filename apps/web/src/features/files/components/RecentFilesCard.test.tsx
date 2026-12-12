import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { describe, expect, test } from "vitest";
import { errorEnvelope } from "../../../test/bootFixtures";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { RecentFilesCard } from "./RecentFilesCard";

const STAMP = "2026-12-01T10:00:00Z";

function recent(id: string, name: string, folderId: string | null, path: string[]) {
  return {
    kind: "file",
    id,
    name,
    folderId,
    description: null,
    contentType: "application/pdf",
    sizeBytes: 2048,
    createdAt: STAMP,
    updatedAt: STAMP,
    path: path.map((step, index) => ({ id: `p${String(index)}`, name: step })),
  };
}

async function renderCard() {
  await renderFeature(
    <MemoryRouter>
      <RecentFilesCard />
    </MemoryRouter>,
  );
}

describe("component_recent_files_card", () => {
  test("each file name is a link to the folder that holds it", async () => {
    server.use(
      http.get("*/api/v1/files/recent", () =>
        HttpResponse.json([
          recent("f1", "contract.pdf", "d1", ["Projects"]),
          recent("f2", "notes.pdf", null, []),
        ]),
      ),
    );
    await renderCard();

    const inFolder = await screen.findByRole("link", { name: "contract.pdf" });
    expect(inFolder.getAttribute("href")).toBe("/files?folder=d1");
    expect(screen.getByRole("link", { name: "notes.pdf" }).getAttribute("href")).toBe("/files");
    const row = inFolder.closest("tr") as HTMLElement;
    expect(within(row).getByText("Projects")).toBeDefined();
    expect(screen.getByRole("link", { name: /See all/ }).getAttribute("href")).toBe("/files");
  });

  test("no files yet offers the upload", async () => {
    await renderCard();
    expect(await screen.findByText("No files yet")).toBeDefined();
    expect(screen.getByRole("button", { name: /Upload files/ })).toBeDefined();
  });

  test("a failed load offers a retry that recovers", async () => {
    let calls = 0;
    server.use(
      http.get("*/api/v1/files/recent", () => {
        calls += 1;
        return calls === 1
          ? errorEnvelope("NOT_FOUND", 404, "req-recent")
          : HttpResponse.json([recent("f1", "contract.pdf", null, [])]);
      }),
    );
    await renderCard();
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("link", { name: "contract.pdf" })).toBeDefined();
  });
});
