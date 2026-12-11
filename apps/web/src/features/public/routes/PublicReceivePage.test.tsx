import { screen, waitFor } from "@testing-library/react";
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

function receiveServer(overrides: Record<string, unknown> = {}, password: string | null = null) {
  const sessions: unknown[] = [];
  const plans: unknown[] = [];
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
      plans.push(await request.json());
      // Stop before any TUS traffic: the test only checks what was planned.
      return errorEnvelope("REVERSE_SHARE_LIMIT_REACHED", 409, "req-rs");
    }),
  );
  return { sessions, plans };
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
    await userEvent.click(screen.getByRole("button", { name: "Send 1 files" }));
    await waitFor(() => {
      expect(plans).toHaveLength(1);
    });
    expect(sessions[0]).toMatchObject({ uploaderName: "Ayşe", uploaderEmail: null });
    expect(sessions[0]).not.toHaveProperty("description");
    expect(plans[0]).toMatchObject({ files: [{ name: "cake.jpg", sizeBytes: 10 }] });
  });

  test("component_receive_page_shows_a_wrong_password", async () => {
    const { plans } = receiveServer({ passwordRequired: true }, "abcd1234");
    await renderPage();
    await userEvent.upload(fileInput(), file("cake.jpg", 10, "image/jpeg"));
    await userEvent.type(screen.getByLabelText("Your name"), "Ayşe");
    await userEvent.type(screen.getByLabelText(/Password/), "nope1234");
    await userEvent.click(screen.getByRole("button", { name: "Send 1 files" }));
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
