import { screen, waitFor, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { components } from "../../../shared/api/schema";
import { chooseOption, expectNoDialog, findDialog, renderAdmin } from "../../../test/renderAdmin";
import { resetSessionHarness } from "../../../test/renderSession";
import { server } from "../../../test/server";

type AuditEvent = components["schemas"]["AuditEventItem"];

const FIREFOX_ON_LINUX = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";

function auditFixture(overrides: Partial<AuditEvent> & { id: string }): AuditEvent {
  return {
    occurredAt: "2026-12-15T09:30:00.000Z",
    action: "LOGIN_SUCCEEDED",
    group: "security",
    actorType: "user",
    actorUsername: "ada",
    actorRole: "admin",
    actorLabel: null,
    targetType: "user",
    targetId: null,
    targetLabel: "Ada Lovelace",
    result: "success",
    errorCode: null,
    clientIp: "203.0.113.7",
    userAgent: FIREFOX_ON_LINUX,
    requestId: "req-audit-1",
    metadata: null,
    ...overrides,
  };
}

function defaultEvents(): AuditEvent[] {
  return [
    auditFixture({ id: "019a0000-0000-7000-8000-000000000a01", metadata: { method: "password" } }),
    auditFixture({
      id: "019a0000-0000-7000-8000-000000000a02",
      occurredAt: "2026-12-15T09:00:00.000Z",
      action: "LOGIN_FAILED",
      actorType: "anonymous",
      actorUsername: null,
      actorRole: null,
      actorLabel: "mallory",
      targetType: null,
      targetLabel: null,
      result: "failure",
      errorCode: "AUTH_INVALID_CREDENTIALS",
    }),
    auditFixture({
      id: "019a0000-0000-7000-8000-000000000a03",
      occurredAt: "2026-12-14T23:00:00.000Z",
      action: "JOB_DEAD_LETTERED",
      group: "system",
      actorType: "system",
      actorUsername: null,
      actorRole: null,
      targetType: "job",
      targetLabel: null,
      result: "failure",
      clientIp: null,
      userAgent: null,
      requestId: null,
    }),
  ];
}

/** Answers the audit list like the server: filtered, newest first, without a total. */
function installAudit(events: AuditEvent[] = defaultEvents()) {
  const queries: URLSearchParams[] = [];
  server.use(
    http.get("*/api/v1/admin/audit", ({ request }) => {
      const query = new URL(request.url).searchParams;
      queries.push(query);
      const q = query.get("q")?.toLowerCase();
      const items = events.filter(
        (event) =>
          (query.get("group") === null || event.group === query.get("group")) &&
          (query.get("result") === null || event.result === query.get("result")) &&
          (q === undefined ||
            [event.actorUsername, event.actorLabel, event.targetLabel, event.clientIp].some(
              (value) => value?.toLowerCase().includes(q) === true,
            )),
      );
      return HttpResponse.json({ items, nextCursor: null, totalCount: null });
    }),
  );
  return queries;
}

/** A laptop-wide window: every responsive column of the audit table renders. */
function stubDesktop() {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("min-width") && !query.includes("max-width"),
    media: query,
    onchange: null,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    addListener: () => undefined,
    removeListener: () => undefined,
    dispatchEvent: () => false,
  }));
}

async function findEventRow(label: string): Promise<HTMLElement> {
  const link = await screen.findByRole("button", { name: label });
  const row = link.closest("tr");
  if (row === null) {
    throw new Error(`no table row contains ${label}`);
  }
  return row;
}

beforeEach(() => {
  stubDesktop();
});

afterEach(() => {
  resetSessionHarness();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("admin audit log", () => {
  test("lists who did what, when and from where in the design's columns", async () => {
    installAudit();
    renderAdmin("/admin/audit");

    const signedIn = await findEventRow("Signed in");
    expect(within(signedIn).getByText("ada")).toBeDefined();
    expect(within(signedIn).getByText("Ada Lovelace")).toBeDefined();
    expect(within(signedIn).getByTestId("group-tag").textContent).toBe("Security");
    expect(within(signedIn).getByTestId("result-tag").textContent).toBe("Success");
    expect(within(signedIn).getByText("203.0.113.7")).toBeDefined();

    const failed = await findEventRow("Sign-in failed");
    expect(within(failed).getByText("mallory")).toBeDefined();
    expect(within(failed).getByTestId("result-tag").textContent).toBe("Failed");
    expect(within(failed).getByTestId("no-value")).toBeDefined();

    const system = await findEventRow("Background job failed for good");
    expect(within(system).getByText("System", { selector: "bdi" })).toBeDefined();
    expect(within(system).getByTestId("group-tag").textContent).toBe("System");

    const headers = within(screen.getByTestId("audit-table-frame"))
      .getAllByRole("columnheader")
      .map((header) => header.textContent);
    expect(headers).toEqual(["Time", "Event", "Username", "Target", "Result", "IP address"]);
  });

  test("the filters live in the URL and reach the server", async () => {
    const queries = installAudit();
    const { router, user } = renderAdmin("/admin/audit");
    await findEventRow("Signed in");

    await chooseOption(user, screen.getByRole("combobox", { name: "Event type" }), "System");
    await waitFor(() => {
      expect(router.state.location.search).toBe("?group=system");
    });
    await waitFor(() => {
      expect(queries.at(-1)?.get("group")).toBe("system");
    });
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Signed in" })).toBeNull();
    });

    await chooseOption(user, screen.getByRole("combobox", { name: "Result" }), "Failed");
    await waitFor(() => {
      expect(router.state.location.search).toBe("?group=system&result=failure");
    });

    await user.type(screen.getByRole("searchbox", { name: "Search events" }), "job");
    await waitFor(() => {
      expect(router.state.location.search).toBe("?q=job&group=system&result=failure");
    });
    await waitFor(() => {
      expect(queries.at(-1)?.get("q")).toBe("job");
    });
  });

  test("a date range is sent as the instants that bound its days", async () => {
    const queries = installAudit();
    renderAdmin("/admin/audit?from=2026-12-01&to=2026-12-02");
    await findEventRow("Signed in");

    const query = queries.at(-1);
    expect(query?.get("from")).toBe(new Date(2026, 11, 1).toISOString());
    expect(query?.get("to")).toBe(new Date(2026, 11, 2, 23, 59, 59, 999).toISOString());
  });

  test("an empty filtered list offers to clear the filters", async () => {
    installAudit();
    const { router, user } = renderAdmin("/admin/audit?q=nobody&result=denied");

    expect(await screen.findByText("No events match these filters.")).toBeDefined();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    await waitFor(() => {
      expect(router.state.location.search).toBe("");
    });
    expect(await findEventRow("Signed in")).toBeDefined();
  });

  test("an event opens its details and closes again", async () => {
    installAudit();
    const { user } = renderAdmin("/admin/audit");

    await user.click(await screen.findByRole("button", { name: "Signed in" }));
    const dialog = await findDialog("Signed in");
    const details = within(dialog).getByTestId("audit-details");
    expect(within(details).getByTestId("role-tag").textContent).toBe("Admin");
    expect(within(details).getByText("Firefox on Linux")).toBeDefined();
    expect(within(details).getByText("req-audit-1")).toBeDefined();
    expect(within(details).getByText("203.0.113.7")).toBeDefined();
    expect(within(details).getByText("method")).toBeDefined();
    expect(within(details).getByText("password")).toBeDefined();
    expect(within(dialog).getByTestId("result-tag").textContent).toBe("Success");

    // The footer's button, not the corner cross that antd also names "Close".
    const close = within(dialog)
      .getAllByRole("button", { name: "Close" })
      .find((button) => button.textContent === "Close");
    if (close === undefined) {
      throw new Error("the dialog has no Close button in its footer");
    }
    await user.click(close);
    await expectNoDialog();
  });

  test("a failed event shows its error code", async () => {
    installAudit();
    const { user } = renderAdmin("/admin/audit");

    const row = await findEventRow("Sign-in failed");
    await user.click(row);
    const dialog = await findDialog("Sign-in failed");
    expect(within(dialog).getByText("AUTH_INVALID_CREDENTIALS")).toBeDefined();
    expect(within(dialog).queryByTestId("role-tag")).toBeNull();
  });
});
