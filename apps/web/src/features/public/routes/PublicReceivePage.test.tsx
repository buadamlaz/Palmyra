import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { describe, expect, test, vi } from "vitest";
import { errorEnvelope } from "../../../test/bootFixtures";
import { renderFeature } from "../../../test/renderFeature";
import { server } from "../../../test/server";
import { PublicReceivePage } from "./PublicReceivePage";

function meta(overrides: Record<string, unknown> = {}) {
  return {
    alias: "teslim",
    name: "Wedding photos",
    description: "Share your photos from the day.",
    passwordRequired: false,
    sessionActive: false,
    layout: "standard",
    nameField: "required",
    emailField: "optional",
    descriptionField: "hidden",
    maxFileSizeBytes: 10 * 1024 * 1024,
    maxFiles: 20,
    remainingFiles: 20,
    maxTotalBytes: 1024 ** 3,
    remainingBytes: 1024 ** 3,
    allowedExtensions: ["jpg", "png"],
    expiresAt: null,
    ...overrides,
  };
}

function receiveServer(
  overrides: Record<string, unknown> = {},
  password: string | null = null,
  accept = false,
) {
  const sessions: unknown[] = [];
  const plans: unknown[] = [];
  const completed: string[] = [];
  server.use(
    http.get("*/api/v1/public/reverse-shares/teslim", () => HttpResponse.json(meta(overrides))),
    http.post("*/api/v1/public/reverse-shares/teslim/sessions", async ({ request }) => {
      const body = (await request.json()) as { password?: string };
      sessions.push(body);
      if (password !== null && body.password !== password) {
        return errorEnvelope("SHARE_PASSWORD_INVALID", 401, "req-rs");
      }
      return HttpResponse.json(
        { expiresAt: "2026-12-12T10:00:00Z", filesUploaded: 0, bytesUploaded: 0, completed: false },
        { status: 201 },
      );
    }),
    http.post("*/api/v1/public/reverse-shares/teslim/transfers", async ({ request }) => {
      const body = (await request.json()) as { files: { clientId: string }[] };
      plans.push(body);
      if (!accept) {
        // Stop before any TUS traffic: the link is full.
        return errorEnvelope("REVERSE_SHARE_LIMIT_REACHED", 409, "req-rs");
      }
      return HttpResponse.json(
        {
          id: "transfer-1",
          files: body.files.map((planned, index) => ({
            clientId: planned.clientId,
            itemId: `item-${String(index)}`,
            protocol: "tus",
            tus: { createUrl: "/api/v1/uploads/tus" },
          })),
        },
        { status: 201 },
      );
    }),
    http.post(
      "*/api/v1/uploads/tus",
      () =>
        new HttpResponse(null, {
          status: 201,
          headers: { Location: "http://localhost/api/v1/uploads/tus/u1", "Upload-Offset": "0" },
        }),
    ),
    http.patch("*/api/v1/uploads/tus/u1", async ({ request }) => {
      const offset = Number(request.headers.get("Upload-Offset"));
      const bytes = (await request.arrayBuffer()).byteLength;
      return new HttpResponse(null, {
        status: 204,
        headers: { "Upload-Offset": String(offset + bytes) },
      });
    }),
    http.post("*/api/v1/public/reverse-shares/teslim/transfers/transfer-1/complete", () => {
      completed.push("transfer");
      return HttpResponse.json({ id: "transfer-1" });
    }),
    http.post("*/api/v1/public/reverse-shares/teslim/sessions/current/complete", () => {
      completed.push("session");
      return new HttpResponse(null, { status: 204 });
    }),
  );
  return { sessions, plans, completed };
}

function file(name: string, size: number, type: string) {
  return new File([new Uint8Array(size)], name, { type });
}

function fileInput(): HTMLInputElement {
  const input = document.querySelector<HTMLInputElement>("input[type=file]");
  if (input === null) {
    throw new Error("the drop zone has no file input");
  }
  return input;
}

async function renderPage() {
  await renderFeature(<PublicReceivePage alias="teslim" onHome={vi.fn()} />);
  return screen.findByTestId("receive-page");
}

describe("PublicReceivePage", () => {
  test("component_receive_page_shows_the_link_and_its_rules", async () => {
    receiveServer();
    await renderPage();
    expect(screen.getByRole("heading", { name: "Wedding photos" })).toBeDefined();
    expect(screen.getByText("Share your photos from the day.")).toBeDefined();
    expect(screen.getByText(/Accepted: jpg, png/)).toBeDefined();
    expect(screen.getByLabelText("Your name")).toBeDefined();
    expect(screen.queryByLabelText("Note")).toBeNull();
  });

  test("component_receive_page_rules_are_separate_pieces_that_never_break_inside", async () => {
    receiveServer({ expiresAt: "2026-12-31T18:00:00Z" });
    await renderPage();
    const list = await screen.findByTestId("receive-rules");
    const items = within(list).getAllByRole("listitem");
    expect(items.map((item) => item.getAttribute("data-rule"))).toEqual([
      "types",
      "size",
      "files",
      "total",
      "expires",
    ]);
    // No dot separators to strand at a line start.
    expect(list.textContent).not.toContain("·");
    for (const item of items) {
      const wrapping = item.getAttribute("data-rule") === "types" ? "normal" : "nowrap";
      expect(item.style.whiteSpace).toBe(wrapping);
      expect(item.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
    }
    expect(list.querySelector("[data-rule=size]")?.textContent).toBe("Up to 10 MiB per file");
  });

  test("component_receive_page_flags_a_file_type_the_link_refuses", async () => {
    receiveServer();
    await renderPage();
    await userEvent.upload(fileInput(), file("notes.exe", 10, "application/x-msdownload"), {
      applyAccept: false,
    });
    expect(await screen.findByText("This file type is not accepted.")).toBeDefined();
    const send = screen.getByRole("button", { name: "Send" });
    expect(send).toHaveProperty("disabled", true);
  });

  test("component_receive_page_starts_a_session_with_the_details_then_plans", async () => {
    const { sessions, plans } = receiveServer();
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 file" }));
    await waitFor(() => {
      expect(plans).toHaveLength(1);
    });
    expect(sessions[0]).toMatchObject({ uploaderName: "Ayşe", uploaderEmail: null });
    expect(sessions[0]).not.toHaveProperty("description");
    expect(plans[0]).toMatchObject({ files: [{ name: "cake.jpg", sizeBytes: 10 }] });
  });

  test("component_receive_page_a_refused_batch_offers_another_try_with_the_same_files", async () => {
    const { plans } = receiveServer();
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 file" }));

    expect(await screen.findByTestId("receive-failed")).toBeDefined();
    expect(plans).toHaveLength(1);
    expect(screen.queryByTestId("receive-progress")).toBeNull();
    expect(screen.queryByText("cake.jpg")).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("cake.jpg")).toBeDefined();
    expect(screen.queryByTestId("receive-failed")).toBeNull();
    expect(screen.getByRole("button", { name: "Send 1 file" })).toHaveProperty("disabled", false);
  });

  test("component_receive_page_a_landed_upload_ends_on_the_done_card", async () => {
    const { completed } = receiveServer({}, null, true);
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 file" }));

    expect(await screen.findByTestId("receive-done")).toBeDefined();
    expect(screen.getByText("Files sent")).toBeDefined();
    // The transfer is completed once, then the upload session.
    expect(completed).toEqual(["transfer", "session"]);
  });

  test("component_receive_page_a_failed_upload_releases_its_room_on_the_link", async () => {
    receiveServer({}, null, true);
    const canceled: string[] = [];
    server.use(
      http.patch("*/api/v1/uploads/tus/u1", () => errorEnvelope("FILE_TOO_LARGE", 413, "req-tus")),
      http.delete("*/api/v1/public/reverse-shares/teslim/transfers/:id", ({ params }) => {
        canceled.push(String(params.id));
        return new HttpResponse(null, { status: 204 });
      }),
    );
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 file" }));

    expect(await screen.findByTestId("receive-failed")).toBeDefined();
    await waitFor(() => {
      expect(canceled).toEqual(["transfer-1"]);
    });
  });

  test("component_receive_page_finishing_waits_while_a_file_is_stored", async () => {
    const { completed } = receiveServer({}, null, true);
    let finishing = 0;
    server.use(
      http.post("*/api/v1/public/reverse-shares/teslim/sessions/current/complete", () => {
        finishing += 1;
        if (finishing === 1) {
          return errorEnvelope("TRANSFER_SESSION_STATE_INVALID", 409, "req-rs");
        }
        completed.push("session");
        return new HttpResponse(null, { status: 204 });
      }),
    );
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 file" }));

    expect(await screen.findByTestId("receive-done", {}, { timeout: 4000 })).toBeDefined();
    expect(finishing).toBe(2);
    expect(completed).toEqual(["transfer", "session"]);
  });

  test("component_receive_page_shows_a_wrong_password", async () => {
    const { plans } = receiveServer({ passwordRequired: true }, "abcd1234");
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.type(screen.getByLabelText(/Password/), "nope1234");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 file" }));
    expect(await screen.findByText("Wrong password. Please try again.")).toBeDefined();
    expect(plans).toHaveLength(0);
  });

  test("component_receive_page_says_when_the_link_is_gone", async () => {
    server.use(
      http.get("*/api/v1/public/reverse-shares/teslim", () =>
        errorEnvelope("REVERSE_SHARE_EXPIRED", 410, "req-rs"),
      ),
    );
    await renderFeature(<PublicReceivePage alias="teslim" onHome={vi.fn()} />);
    expect(await screen.findByText("This upload link is not available")).toBeDefined();
  });
});
