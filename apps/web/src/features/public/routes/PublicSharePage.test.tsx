import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, test, vi } from "vitest";
import { errorEnvelope } from "../../../test/bootFixtures";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { PublicSharePage } from "./PublicSharePage";

const STAMP = "2026-12-01T10:00:00Z";

function meta(overrides: Record<string, unknown> = {}) {
  return {
    alias: "teslim",
    name: "Project files",
    description: "Final versions.",
    ownerName: null,
    passwordRequired: false,
    granted: false,
    expiresAt: null,
    createdAt: STAMP,
    itemCount: 2,
    ...overrides,
  };
}

function entry(kind: "file" | "folder", id: string, name: string, mimeType: string | null = null) {
  return {
    kind,
    id,
    name,
    sizeBytes: kind === "file" ? 2048 : null,
    mimeType,
    description: null,
    createdAt: STAMP,
    updatedAt: STAMP,
  };
}

function errorBody(code: string, status: number) {
  return errorEnvelope(code, status, "req-share");
}

/** A share server: grants are remembered the way the cookie would be. */
function shareServer({ password = null as string | null, ownerName = null as string | null } = {}) {
  let granted = false;
  const authorizations: unknown[] = [];
  const folders: string[] = [];
  server.use(
    http.get("*/api/v1/public/shares/teslim", () =>
      HttpResponse.json(meta({ granted, passwordRequired: password !== null, ownerName })),
    ),
    http.post("*/api/v1/public/shares/teslim/authorize", async ({ request }) => {
      const body = (await request.json()) as { password?: string };
      authorizations.push(body);
      if (password !== null && body.password !== password) {
        return errorBody("SHARE_PASSWORD_INVALID", 401);
      }
      granted = true;
      return new HttpResponse(null, { status: 204 });
    }),
    http.get("*/api/v1/public/shares/teslim/items", ({ request }) => {
      if (!granted) {
        return errorBody("SHARE_GRANT_REQUIRED", 401);
      }
      const folder = new URL(request.url).searchParams.get("folder");
      folders.push(folder ?? "root");
      if (folder === "d1") {
        return HttpResponse.json({
          folder: { id: "d1", name: "Photos" },
          path: [{ id: "d1", name: "Photos" }],
          items: [entry("file", "f2", "beach.jpg", "image/jpeg")],
        });
      }
      return HttpResponse.json({
        folder: null,
        path: [],
        items: [
          entry("folder", "d1", "Photos"),
          entry("file", "f1", "contract.pdf", "application/pdf"),
        ],
      });
    }),
    http.get("*/api/v1/public/shares/missing", () => errorBody("SHARE_NOT_AVAILABLE", 404)),
  );
  return { authorizations, folders };
}

function renderPage(alias = "teslim", onHome = vi.fn()) {
  return renderFeature(
    <MemoryRouter initialEntries={[`/s/${alias}`]}>
      <PublicSharePage alias={alias} onHome={onHome} />
    </MemoryRouter>,
  );
}

describe("PublicSharePage", () => {
  test("component_public_share_unknown_link_is_one_uniform_not_available_page", async () => {
    shareServer();
    const onHome = vi.fn();
    await renderPage("missing", onHome);
    const panel = await screen.findByTestId("share-unavailable");
    expect(within(panel).getByText("This link is not available")).toBeDefined();
    await userEvent.click(within(panel).getByRole("button", { name: "Go to the home page" }));
    expect(onHome).toHaveBeenCalledOnce();
  });

  test("component_public_share_open_share_authorizes_without_a_password_and_lists_files", async () => {
    const state = shareServer();
    await renderPage();
    const list = await screen.findByTestId("share-items");
    expect(within(list).getByText("contract.pdf")).toBeDefined();
    expect(within(list).getByText("Photos")).toBeDefined();
    expect(state.authorizations).toEqual([{}]);
    expect(screen.getByText("Final versions.")).toBeDefined();
    expect(within(list).getByRole("button", { name: "Download contract.pdf" })).toBeDefined();
  });

  test("component_public_share_empty_values_use_the_one_no_value_mark", async () => {
    shareServer();
    await renderPage();
    const list = await screen.findByTestId("share-items");
    await within(list).findByText("contract.pdf");

    const marks = within(list).getAllByTestId("no-value");
    expect(marks.length).toBeGreaterThan(0);
    for (const mark of marks) {
      expect(mark.textContent).toBe("—No value");
    }
    // No bare dash anywhere in the list: the folder size and the missing
    // descriptions all go through the one mark.
    for (const dash of ["-", "–", "—"]) {
      for (const element of within(list).queryAllByText(dash)) {
        expect(element.closest("[data-testid=no-value]")).not.toBeNull();
      }
    }
  });

  test("component_public_share_names_are_isolated_in_a_right_to_left_language", async () => {
    shareServer();
    await renderFeature(
      <MemoryRouter initialEntries={["/s/teslim"]}>
        <PublicSharePage alias="teslim" onHome={vi.fn()} />
      </MemoryRouter>,
      { locale: "fa-IR" },
    );
    const list = await screen.findByTestId("share-items");
    expect(within(list).getByText("contract.pdf").tagName).toBe("BDI");
    expect(within(list).getByText("Photos").tagName).toBe("BDI");
  });

  test("component_public_share_view_switch_is_named_for_screen_readers", async () => {
    shareServer();
    await renderPage();
    await screen.findByTestId("share-items");
    const group = screen.getByRole("radiogroup", { name: "View" });
    expect(within(group).getByRole("radio", { name: "Table" })).toBeDefined();
    expect(within(group).getByRole("radio", { name: "Grid" })).toBeDefined();
  });

  test("component_public_share_opens_a_shared_folder_and_returns_to_the_root", async () => {
    const state = shareServer();
    await renderPage();
    const list = await screen.findByTestId("share-items");
    await userEvent.click(within(list).getByText("Photos"));
    expect(await screen.findByText("beach.jpg")).toBeDefined();
    expect(state.folders).toContain("d1");
    await userEvent.click(screen.getByText("Root"));
    expect(await screen.findByText("contract.pdf")).toBeDefined();
  });

  test("component_public_share_password_gate_reports_a_wrong_password_then_unlocks", async () => {
    const state = shareServer({ password: "correct-horse" });
    await renderPage();
    const gate = await screen.findByTestId("share-password");
    expect(within(gate).getByText("This share is password protected")).toBeDefined();
    const field = within(gate).getByLabelText("Password");
    await userEvent.type(field, "wrong-pass");
    await userEvent.click(within(gate).getByRole("button", { name: "Unlock" }));
    expect(await within(gate).findByText("Wrong password. Please try again.")).toBeDefined();
    await userEvent.clear(field);
    await userEvent.type(field, "correct-horse");
    await userEvent.click(within(gate).getByRole("button", { name: "Unlock" }));
    expect(await screen.findByTestId("share-items")).toBeDefined();
    expect(state.authorizations).toEqual([
      { password: "wrong-pass" },
      { password: "correct-horse" },
    ]);
  });

  test("component_public_share_password_lockout_tells_how_long_to_wait", async () => {
    shareServer({ password: "correct-horse" });
    server.use(
      http.post("*/api/v1/public/shares/teslim/authorize", () =>
        errorEnvelope("RATE_LIMITED", 429, "req-429", {
          headers: { "Retry-After": "900" },
          details: { scope: "share.password.failures" },
        }),
      ),
    );
    await renderPage();
    const gate = await screen.findByTestId("share-password");
    await userEvent.type(within(gate).getByLabelText("Password"), "guess");
    await userEvent.click(within(gate).getByRole("button", { name: "Unlock" }));
    expect(await within(gate).findByText("You can try again in 15 minutes.")).toBeDefined();
    expect(within(gate).queryByText("Wrong password. Please try again.")).toBeNull();
  });

  test("component_public_share_names_the_owner_only_when_the_server_does", async () => {
    shareServer({ ownerName: "Deniz Aydın" });
    await renderPage();
    await screen.findByTestId("share-items");
    expect(screen.getByText(/Shared by Deniz Aydın/)).toBeDefined();
  });

  test("component_public_share_lost_grant_offers_to_open_the_share_again", async () => {
    shareServer();
    let lost = true;
    server.use(
      http.get("*/api/v1/public/shares/teslim", () => HttpResponse.json(meta({ granted: true }))),
      http.get("*/api/v1/public/shares/teslim/items", () => {
        if (lost) {
          lost = false;
          return errorBody("SHARE_GRANT_REQUIRED", 401);
        }
        return HttpResponse.json({ folder: null, path: [], items: [] });
      }),
    );
    await renderPage();
    const reopen = await screen.findByRole("button", { name: "Open again" });
    await userEvent.click(reopen);
    await waitFor(() => {
      expect(screen.getByText("This share has no files")).toBeDefined();
    });
  });

  describe("downloads", () => {
    afterEach(() => {
      vi.restoreAllMocks();
    });

    function captureLinks() {
      const hrefs: string[] = [];
      vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
        this: HTMLAnchorElement,
      ) {
        hrefs.push(this.href);
      });
      return hrefs;
    }

    test("component_public_share_download_all_streams_one_zip_of_the_share", async () => {
      shareServer();
      const hrefs = captureLinks();
      await renderPage();
      await screen.findByTestId("share-items");
      await userEvent.click(screen.getByRole("button", { name: "Download all" }));
      expect(hrefs).toHaveLength(1);
      expect(new URL(hrefs[0] ?? "").pathname).toBe("/api/v1/public/shares/teslim/archive");
      expect(new URL(hrefs[0] ?? "").search).toBe("");
    });

    test("component_public_share_downloads_the_selected_items_as_one_zip", async () => {
      shareServer();
      const hrefs = captureLinks();
      await renderPage();
      const list = await screen.findByTestId("share-items");
      // The first box selects every row.
      const [all] = within(list).getAllByRole("checkbox");
      if (all === undefined) {
        throw new Error("no select-all box");
      }
      await userEvent.click(all);
      expect(screen.getByText("2 selected")).toBeDefined();
      await userEvent.click(screen.getByRole("button", { name: "Download selected" }));
      const url = new URL(hrefs[0] ?? "");
      expect(url.pathname).toBe("/api/v1/public/shares/teslim/archive");
      expect(url.searchParams.get("files")).toBe("f1");
      expect(url.searchParams.get("folders")).toBe("d1");
    });

    test("component_public_share_one_file_downloads_directly", async () => {
      shareServer();
      const hrefs = captureLinks();
      await renderPage();
      const list = await screen.findByTestId("share-items");
      await userEvent.click(within(list).getByRole("button", { name: "Download contract.pdf" }));
      expect(new URL(hrefs[0] ?? "").pathname).toBe(
        "/api/v1/public/shares/teslim/files/f1/content",
      );
    });
  });

  test("component_public_share_search_filters_the_current_folder", async () => {
    shareServer();
    await renderPage();
    const list = await screen.findByTestId("share-items");
    await userEvent.type(screen.getByRole("textbox", { name: "Search files…" }), "contr");
    expect(within(list).getByText("contract.pdf")).toBeDefined();
    expect(within(list).queryByText("Photos")).toBeNull();
    await userEvent.type(screen.getByRole("textbox", { name: "Search files…" }), "zzz");
    expect(await screen.findByText("No matching files")).toBeDefined();
  });
});
