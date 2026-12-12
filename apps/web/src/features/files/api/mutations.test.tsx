import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, test } from "vitest";
import { apiFetch } from "../../../shared/api/apiFetch";
import { qk } from "../../../shared/api/query-keys";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { useCreateFolder } from "./mutations";

function CreateButton() {
  const create = useCreateFolder();
  return (
    <button
      type="button"
      onClick={() => {
        create.mutate({ name: "Reports", parentId: null });
      }}
    >
      {create.status}
    </button>
  );
}

describe("unit_files_mutations_refresh", () => {
  test("a new folder marks the overview figures and storage usage stale", async () => {
    server.use(
      http.post("*/api/v1/folders", () =>
        HttpResponse.json(
          {
            kind: "folder",
            id: "d9",
            name: "Reports",
            parentId: null,
            description: null,
            createdAt: "2026-12-01T10:00:00Z",
            updatedAt: "2026-12-01T10:00:00Z",
          },
          { status: 201 },
        ),
      ),
    );
    const { queryClient } = await renderFeature(<CreateButton />);
    await queryClient.query({
      queryKey: qk.me.overview(),
      queryFn: () => apiFetch("get", "/profile/overview"),
    });
    await queryClient.query({
      queryKey: qk.me.usage(),
      queryFn: () => apiFetch("get", "/profile/usage"),
    });
    expect(queryClient.getQueryState(qk.me.overview())?.isInvalidated).toBe(false);

    await userEvent.click(screen.getByRole("button", { name: "idle" }));

    expect(await screen.findByRole("button", { name: "success" })).toBeDefined();
    expect(queryClient.getQueryState(qk.me.overview())?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(qk.me.usage())?.isInvalidated).toBe(true);
  });
});
