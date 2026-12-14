import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { MemoryRouter } from "react-router";
import { describe, expect, test, vi } from "vitest";
import { must } from "../../../test/must";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { PageHeader } from "../../../shared/ui/PageHeader";
import { FilesPage } from "./FilesPage";

const STAMP = "2026-12-01T10:00:00Z";

function folder(id: string, name: string, parentId: string | null = null) {
  return {
    kind: "folder",
    id,
    name,
    parentId,
    description: null,
    fileCount: 1,
    subfolderCount: 0,
    totalBytes: 2048,
    createdAt: STAMP,
    updatedAt: STAMP,
  };
}

function file(id: string, name: string, folderId: string | null = null) {
  return {
    kind: "file",
    id,
    name,
    folderId,
    description: null,
    contentType: "application/pdf",
    sizeBytes: 1024,
    createdAt: STAMP,
    updatedAt: STAMP,
  };
}

function page(items: unknown[]) {
  return { items, nextCursor: null, totalCount: items.length };
}

function listing() {
  const seen: URLSearchParams[] = [];
  server.use(
    http.get("*/api/v1/files", ({ request }) => {
      const params = new URL(request.url).searchParams;
      seen.push(params);
      if (params.get("q") !== null) {
        return HttpResponse.json(
          page([{ ...file("f9", "report.pdf", "d1"), path: [{ id: "d1", name: "Projects" }] }]),
        );
      }
      if (params.get("folderId") === "d1") {
        return HttpResponse.json(page([file("f2", "plan.pdf", "d1")]));
      }
      return HttpResponse.json(page([folder("d1", "Projects"), file("f1", "notes.pdf")]));
    }),
    http.get("*/api/v1/folders/d1", () =>
      HttpResponse.json({ ...folder("d1", "Projects"), path: [{ id: "d1", name: "Projects" }] }),
    ),
  );
  return seen;
}

function renderPage(entry = "/files") {
  return renderFeature(
    <MemoryRouter initialEntries={[entry]}>
      <FilesPage
        header={(actions, crumbs) => (
          <div data-testid="header">
            <PageHeader
              icon={null}
              title="My Files"
              home={{ label: "Overview", icon: null, to: "/overview" }}
              crumbs={crumbs}
              actions={actions}
            />
          </div>
        )}
      />
    </MemoryRouter>,
  );
}

describe("component_files_browser", () => {
  test("lists the root, opens a folder and shows its path", async () => {
    const seen = listing();
    await renderPage();

    const table = await screen.findByTestId("files-table");
    expect(within(table).getByText("Projects")).toBeDefined();
    expect(within(table).getByText("notes.pdf")).toBeDefined();
    expect(seen[0]?.get("folderId")).toBeNull();

    await userEvent.click(within(table).getByText("Projects"));

    expect(await screen.findByText("plan.pdf")).toBeDefined();
    expect(seen.some((params) => params.get("folderId") === "d1")).toBe(true);
    const crumbs = screen.getByTestId("page-header");
    await waitFor(() => {
      expect(within(crumbs).getByText("Projects").closest("[aria-current]")).not.toBeNull();
    });
    expect(within(crumbs).getByRole("link", { name: "My Files" })).toBeDefined();
  });

  test("search lists matching files with their folder path", async () => {
    const seen = listing();
    await renderPage();
    await screen.findByTestId("files-table");

    await userEvent.type(screen.getByRole("searchbox", { name: "Search files" }), "report{Enter}");

    expect(await screen.findByText("report.pdf")).toBeDefined();
    expect(screen.getByText("My Files / Projects")).toBeDefined();
    expect(
      within(screen.getByTestId("page-header")).getByText('Results for "report"'),
    ).toBeDefined();
    expect(seen.some((params) => params.get("q") === "report")).toBe(true);
  });

  test("creates a folder in the open folder", async () => {
    listing();
    let body: unknown = null;
    server.use(
      http.post("*/api/v1/folders", async ({ request }) => {
        body = await request.json();
        return HttpResponse.json(folder("d2", "Invoices", "d1"), { status: 201 });
      }),
    );
    await renderPage("/files?folder=d1");
    await screen.findByText("plan.pdf");

    await userEvent.click(
      within(screen.getByTestId("header")).getByRole("button", { name: "Create folder" }),
    );
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Name"), "Invoices");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    await waitFor(() => {
      expect(body).toEqual({ name: "Invoices", parentId: "d1" });
    });
  });

  test("the create folder dialog takes the name from the keyboard and Enter creates", async () => {
    listing();
    let body: unknown = null;
    server.use(
      http.post("*/api/v1/folders", async ({ request }) => {
        body = await request.json();
        return HttpResponse.json(folder("d2", "Invoices"), { status: 201 });
      }),
    );
    await renderPage();
    await screen.findByTestId("files-table");

    await userEvent.click(
      within(screen.getByTestId("header")).getByRole("button", { name: "Create folder" }),
    );
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => {
      expect(document.activeElement).toBe(within(dialog).getByLabelText("Name"));
    });
    await userEvent.keyboard("Invoices{Enter}");

    await waitFor(() => {
      expect(body).toEqual({ name: "Invoices", parentId: null });
    });
  });

  test("rename from the menu edits the name in place with the stem selected", async () => {
    listing();
    await renderPage();
    const table = await screen.findByTestId("files-table");

    await userEvent.click(
      within(table).getByRole("button", { name: "More actions for notes.pdf" }),
    );
    await userEvent.click(await screen.findByRole("menuitem", { name: /Rename/ }));
    expect(screen.queryByRole("dialog")).toBeNull();
    const input = within(table).getByRole<HTMLInputElement>("textbox", {
      name: "New name for notes.pdf",
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(input);
    });
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, "notes".length]);
  });

  test("the pencil beside a name renames in place and the check mark saves", async () => {
    listing();
    let body: unknown = null;
    server.use(
      http.patch("*/api/v1/files/f1", async ({ request }) => {
        body = await request.json();
        return HttpResponse.json(file("f1", "minutes.pdf"));
      }),
    );
    await renderPage();
    const table = await screen.findByTestId("files-table");

    await userEvent.click(within(table).getByRole("button", { name: "Rename notes.pdf" }));
    const input = within(table).getByRole("textbox", { name: "New name for notes.pdf" });
    await userEvent.clear(input);
    await userEvent.type(input, "minutes.pdf");
    await userEvent.click(within(table).getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(body).toEqual({ name: "minutes.pdf" });
    });
    expect(within(table).queryByRole("textbox", { name: "New name for notes.pdf" })).toBeNull();
  });

  test("a rename that changes the extension redraws the type icon", async () => {
    const SHEET = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    let renamed = false;
    const current = () =>
      renamed ? { ...file("f1", "notes.xlsx"), contentType: SHEET } : file("f1", "notes.pdf");
    server.use(
      http.get("*/api/v1/files", () => HttpResponse.json(page([current()]))),
      http.patch("*/api/v1/files/f1", () => {
        renamed = true;
        return HttpResponse.json(current());
      }),
    );
    await renderPage();
    const table = await screen.findByTestId("files-table");
    const toneOf = (name: string) =>
      within(table)
        .getByText(name)
        .closest("tr")
        ?.querySelector("[data-tone]")
        ?.getAttribute("data-tone");
    expect(toneOf("notes.pdf")).toBe("pdf");

    await userEvent.click(within(table).getByRole("button", { name: "Rename notes.pdf" }));
    const input = within(table).getByRole("textbox", { name: "New name for notes.pdf" });
    await userEvent.clear(input);
    await userEvent.type(input, "notes.xlsx");
    await userEvent.click(within(table).getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(toneOf("notes.xlsx")).toBe("sheet");
    });
  });

  test("the cross cancels a rename without a request", async () => {
    listing();
    let calls = 0;
    server.use(
      http.patch("*/api/v1/files/f1", () => {
        calls += 1;
        return HttpResponse.json(file("f1", "notes.pdf"));
      }),
    );
    await renderPage();
    const table = await screen.findByTestId("files-table");

    await userEvent.click(within(table).getByRole("button", { name: "Rename notes.pdf" }));
    await userEvent.type(
      within(table).getByRole("textbox", { name: "New name for notes.pdf" }),
      "x",
    );
    await userEvent.click(within(table).getByRole("button", { name: "Cancel" }));

    expect(within(table).queryByRole("textbox", { name: "New name for notes.pdf" })).toBeNull();
    expect(calls).toBe(0);
  });

  test("an empty name is refused before any request", async () => {
    listing();
    await renderPage();
    await screen.findByTestId("files-table");

    await userEvent.click(screen.getByRole("button", { name: "Create folder" }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.click(within(dialog).getByRole("button", { name: "Create" }));

    expect(within(dialog).getByRole("alert").textContent).toBe("Enter a name.");
  });

  test("delete shows the impact, including shares, before deleting the selection", async () => {
    listing();
    let deleted: unknown = null;
    server.use(
      http.post("*/api/v1/files/batch/deletion-impact", () =>
        HttpResponse.json({
          files: 2,
          folders: 1,
          totalBytes: 3072,
          affectedEmbeds: 0,
          affectedShareCount: 1,
          affectedShares: [{ id: "s1", alias: "abc", name: "Client share", remainingItems: 0 }],
        }),
      ),
      http.post("*/api/v1/files/batch/delete", async ({ request }) => {
        deleted = await request.json();
        return HttpResponse.json({ succeeded: ["d1", "f1"], failed: [] });
      }),
    );
    await renderPage();
    const table = await screen.findByTestId("files-table");

    for (const checkbox of within(table).getAllByRole("checkbox").slice(1)) {
      await userEvent.click(checkbox);
    }
    const bar = screen.getByTestId("files-selection");
    expect(within(bar).getByText("Selected: 2")).toBeDefined();
    await userEvent.click(within(bar).getByRole("button", { name: "Delete" }));

    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText("Client share")).toBeDefined();
    // As in Palmr v3, the title carries the action icon.
    expect(dialog.querySelector(".ant-modal-title svg.tabler-icon-trash")).not.toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: "Delete" }));

    await waitFor(() => {
      expect(deleted).toEqual({ fileIds: ["f1"], folderIds: ["d1"] });
    });
  });

  test("the selection bar names the selection on the start side and groups the actions at the end", async () => {
    listing();
    await renderPage();
    const table = await screen.findByTestId("files-table");
    const [, folderBox, fileBox] = within(table).getAllByRole("checkbox");

    await userEvent.click(must(fileBox));
    const bar = screen.getByRole("toolbar", { name: "Actions for the selection" });
    expect(within(bar).getByText("Selected: 1")).toBeDefined();
    expect(within(bar).getByTestId("files-selection-size").textContent).toBe("1 KiB");
    const buttons = within(bar)
      .getAllByRole("button")
      .map((button) => button.textContent);
    expect(buttons).toEqual(["Clear selection", "Download", "Move", "Delete"]);

    // A folder in the selection still downloads, as one ZIP.
    await userEvent.click(must(folderBox));
    expect(within(bar).getByText("Selected: 2")).toBeDefined();
    expect(within(bar).getByTestId("files-selection-size").textContent).toBe("3 KiB");
    expect(within(bar).getByRole("button", { name: "Download" })).toBeDefined();

    await userEvent.click(within(bar).getByRole("button", { name: "Clear selection" }));
    expect(screen.queryByTestId("files-selection")).toBeNull();
  });

  test("one selected file downloads as itself, anything more as one ZIP", async () => {
    listing();
    const hrefs: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      hrefs.push(this.href);
    });
    await renderPage();
    const table = await screen.findByTestId("files-table");
    const [, folderBox, fileBox] = within(table).getAllByRole("checkbox");

    await userEvent.click(must(fileBox));
    const bar = screen.getByRole("toolbar", { name: "Actions for the selection" });
    await userEvent.click(within(bar).getByRole("button", { name: "Download" }));
    expect(hrefs).toHaveLength(1);
    expect(new URL(must(hrefs[0])).pathname).toBe("/api/v1/files/f1/content");

    await userEvent.click(must(folderBox));
    await userEvent.click(within(bar).getByRole("button", { name: "Download" }));
    expect(hrefs).toHaveLength(2);
    const both = new URL(must(hrefs[1]));
    expect(both.pathname).toBe("/api/v1/files/archive");
    expect(both.searchParams.get("files")).toBe("f1");
    expect(both.searchParams.get("folders")).toBe("d1");

    await userEvent.click(must(fileBox));
    await userEvent.click(within(bar).getByRole("button", { name: "Download" }));
    expect(hrefs).toHaveLength(3);
    const folderOnly = new URL(must(hrefs[2]));
    expect(folderOnly.pathname).toBe("/api/v1/files/archive");
    expect(folderOnly.searchParams.get("files")).toBeNull();
    expect(folderOnly.searchParams.get("folders")).toBe("d1");
    vi.restoreAllMocks();
  });

  test("in a right-to-left language a name is isolated from the page direction", async () => {
    listing();
    await renderFeature(
      <MemoryRouter initialEntries={["/files"]}>
        <FilesPage header={(actions) => <div>{actions}</div>} />
      </MemoryRouter>,
      { locale: "he-IL" },
    );
    const table = await screen.findByTestId("files-table");
    expect(within(table).getByText("notes.pdf").tagName).toBe("BDI");
    expect(within(table).getByText("Projects").tagName).toBe("BDI");
  });

  test("the view switch and the search button are named for screen readers", async () => {
    listing();
    await renderPage();
    await screen.findByTestId("files-table");

    const group = screen.getByRole("radiogroup", { name: "View" });
    expect(within(group).getByRole("radio", { name: "Table" })).toBeDefined();
    expect(within(group).getByRole("radio", { name: "Grid" })).toBeDefined();
    expect(screen.getByRole("button", { name: "Search" })).toBeDefined();
  });

  test("the grid view is remembered", async () => {
    listing();
    window.localStorage.removeItem("files-view-mode");
    await renderPage();
    await screen.findByTestId("files-table");

    await userEvent.click(screen.getByTitle("Grid"));

    expect(await screen.findByTestId("files-grid")).toBeDefined();
    expect(window.localStorage.getItem("files-view-mode")).toBe("grid");
    window.localStorage.removeItem("files-view-mode");
  });

  test("rows show coloured type tiles and the description column", async () => {
    listing();
    await renderPage();
    const table = await screen.findByTestId("files-table");

    const tones = [...table.querySelectorAll("[data-tone]")].map((tile) =>
      tile.getAttribute("data-tone"),
    );
    expect(tones).toEqual(["folder", "pdf"]);
    expect(within(table).getByRole("columnheader", { name: "Description" })).toBeDefined();
    // Screen readers name the actions column, as in every table.
    expect(within(table).getByRole("columnheader", { name: "Actions" })).toBeDefined();
  });

  test("a description is edited in place and saved on Enter", async () => {
    listing();
    let body: unknown = null;
    server.use(
      http.patch("*/api/v1/files/f1", async ({ request }) => {
        body = await request.json();
        return HttpResponse.json({ ...file("f1", "notes.pdf"), description: "Board notes" });
      }),
    );
    await renderPage();
    await screen.findByTestId("files-table");

    await userEvent.click(screen.getByRole("button", { name: "Edit description of notes.pdf" }));
    const field = screen.getByRole("textbox", { name: "Description of notes.pdf" });
    await userEvent.type(field, "Board notes{Enter}");

    await waitFor(() => {
      expect(body).toEqual({ description: "Board notes" });
    });
  });

  test("Escape leaves a description unchanged", async () => {
    listing();
    let calls = 0;
    server.use(
      http.patch("*/api/v1/files/f1", () => {
        calls += 1;
        return HttpResponse.json(file("f1", "notes.pdf"));
      }),
    );
    await renderPage();
    await screen.findByTestId("files-table");

    await userEvent.click(screen.getByRole("button", { name: "Edit description of notes.pdf" }));
    await userEvent.type(
      screen.getByRole("textbox", { name: "Description of notes.pdf" }),
      "x{Escape}",
    );

    expect(screen.queryByRole("textbox", { name: "Description of notes.pdf" })).toBeNull();
    expect(calls).toBe(0);
  });

  test("the sort order is sent to the server and remembered", async () => {
    const seen = listing();
    window.localStorage.removeItem("files-sort");
    await renderPage();
    await screen.findByTestId("files-table");
    expect(seen[0]?.get("sort")).toBe("name:asc");

    await userEvent.click(screen.getByRole("combobox", { name: "Sort by" }));
    await userEvent.click(await screen.findByText("Size (largest)"));

    await waitFor(() => {
      expect(seen.some((params) => params.get("sort") === "size:desc")).toBe(true);
    });
    expect(window.localStorage.getItem("files-sort")).toBe("size:desc");
    window.localStorage.removeItem("files-sort");
  });
});
