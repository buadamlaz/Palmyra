import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { delay, http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { errorEnvelope } from "../../../test/bootFixtures";
import { renderFeature } from "../../../test/renderFeature";
import { stubMatchMedia } from "../../../test/renderSession";
import { server } from "../../../test/server";
import { SetupPage } from "./SetupPage";

const STATUS_URL = "*/api/v1/setup/status";
const SETUP_URL = "*/api/v1/setup";
const LOCALES = ["de-DE", "en-US", "pt-BR"];
const SERVER_PROSE = "UNIQUE constraint failed: users.username_normalized";
// jsdom serves the page from this origin; setup offers it as the public address.
const PAGE_ORIGIN = "http://localhost:3000";
const INVALID_ADDRESS =
  "Enter an address without a path, such as https://files.example.com. Plain http is allowed only on the local network.";

const ADMIN = {
  firstName: "Ada",
  lastName: "Lovelace",
  username: "ada",
  email: "ada@example.test",
  password: "correct horse battery",
};

interface StatusBody {
  setupCompleted: boolean;
  passwordMinLength?: number;
  setupCodeRequired?: boolean;
}

function serveStatus(body: StatusBody = { setupCompleted: false, passwordMinLength: 8 }) {
  server.use(http.get(STATUS_URL, () => HttpResponse.json(body)));
}

function captureSetup(respond: () => Response) {
  const bodies: unknown[] = [];
  server.use(
    http.post(SETUP_URL, async ({ request }) => {
      bodies.push(await request.json());
      return respond();
    }),
  );
  return bodies;
}

async function renderSetup({
  defaultLocale = "en-US",
  onSetupFinished = vi.fn(() => Promise.resolve()),
}: { defaultLocale?: string; onSetupFinished?: () => Promise<void> } = {}) {
  await renderFeature(
    <SetupPage
      defaultLocale={defaultLocale}
      supportedLocales={LOCALES}
      onSetupFinished={onSetupFinished}
    />,
  );
  await screen.findByRole("heading", { level: 1, name: "Set up your instance" });
  return { onSetupFinished, user: userEvent.setup() };
}

/** Leaves the instance step with "Next" and waits for the administrator step. */
async function toAdminStep(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Next" }));
  await screen.findByRole("heading", { level: 2, name: "Administrator account" });
}

async function fillAdmin(user: ReturnType<typeof userEvent.setup>, values = ADMIN) {
  await toAdminStep(user);
  await user.type(screen.getByLabelText("First name"), values.firstName);
  await user.type(screen.getByLabelText("Last name"), values.lastName);
  await user.type(screen.getByLabelText("Username"), values.username);
  await user.type(screen.getByLabelText("Email"), values.email);
  await user.type(screen.getByLabelText("Password"), values.password);
}

async function typeAddress(user: ReturnType<typeof userEvent.setup>, value: string) {
  const field = screen.getByLabelText("Public address (optional)");
  await user.clear(field);
  await user.type(field, value);
}

async function submitButton() {
  const button = screen.getByRole<HTMLButtonElement>("button", { name: "Complete setup" });
  await waitFor(() => {
    expect(button.disabled).toBe(false);
  });
  return button;
}

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("component_setup_form_prefills_palmyra", () => {
  test("appName is pre-filled with exactly Palmyra and the form carries only the setup fields", async () => {
    serveStatus();
    await renderSetup();

    expect(screen.getByLabelText<HTMLInputElement>("Instance name").value).toBe("Palmyra");
    for (const label of ["Language", "Public address (optional)"]) {
      expect(screen.getByLabelText(label)).toBeDefined();
    }
    expect(screen.getByLabelText<HTMLInputElement>("Public address (optional)").value).toBe(
      PAGE_ORIGIN,
    );
    expect(document.querySelectorAll("form input")).toHaveLength(3);
    expect(screen.queryByLabelText("Password")).toBeNull();

    await toAdminStep(userEvent.setup());
    for (const label of ["First name", "Last name", "Username", "Email", "Password"]) {
      expect(screen.getByLabelText(label)).toBeDefined();
    }
    expect(document.querySelectorAll("form input")).toHaveLength(5);
    expect(screen.queryByLabelText(/smtp|description|token|confirm/i)).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
  });

  test("the locale defaults to the bootstrap suggestion and the request uses the accepted shape", async () => {
    serveStatus();
    const bodies = captureSetup(() =>
      HttpResponse.json(
        {
          user: { id: "u1", username: "ada", email: "ada@example.test", role: "admin" },
          mustChangePassword: false,
        },
        { status: 201 },
      ),
    );
    const { user, onSetupFinished } = await renderSetup({ defaultLocale: "pt-BR" });

    expect(screen.getByText("Português (Brasil)")).toBeDefined();
    await fillAdmin(user);
    await user.click(await submitButton());

    await waitFor(() => {
      expect(onSetupFinished).toHaveBeenCalledTimes(1);
    });
    expect(bodies).toEqual([
      { appName: "Palmyra", ...ADMIN, locale: "pt-BR", publicUrl: PAGE_ORIGIN },
    ]);
  });
});

describe("component_setup_public_address", () => {
  const created = () =>
    HttpResponse.json(
      {
        user: { id: "u1", username: "ada", email: "ada@example.test", role: "admin" },
        mustChangePassword: false,
      },
      { status: 201 },
    );

  test("a typed public address is sent normalized next to the setup fields", async () => {
    serveStatus();
    const bodies = captureSetup(created);
    const { user, onSetupFinished } = await renderSetup();

    expect(
      screen.getByText(
        "Filled in with the address you opened this page with. Links you share use this address; local access keeps working either way.",
      ),
    ).toBeDefined();
    await typeAddress(user, "https://files.example.com/");
    await fillAdmin(user);
    await user.click(await submitButton());

    await waitFor(() => {
      expect(onSetupFinished).toHaveBeenCalledTimes(1);
    });
    expect(bodies).toEqual([
      { appName: "Palmyra", ...ADMIN, locale: "en-US", publicUrl: "https://files.example.com" },
    ]);
  });

  test("clearing the offered address sends the setup fields without publicUrl", async () => {
    serveStatus();
    const bodies = captureSetup(created);
    const { user, onSetupFinished } = await renderSetup();

    await user.clear(screen.getByLabelText("Public address (optional)"));
    await fillAdmin(user);
    await user.click(await submitButton());

    await waitFor(() => {
      expect(onSetupFinished).toHaveBeenCalledTimes(1);
    });
    expect(bodies).toEqual([{ appName: "Palmyra", ...ADMIN, locale: "en-US" }]);
  });

  test("an address with a path is refused before anything is sent", async () => {
    serveStatus();
    const bodies = captureSetup(created);
    const { user } = await renderSetup();

    await typeAddress(user, "https://files.example.com/palmyra");
    await user.click(screen.getByRole("button", { name: "Next" }));

    // Refused on the first step: the wizard stays there, on the field.
    expect(await screen.findByText(INVALID_ADDRESS)).toBeDefined();
    const field = screen.getByLabelText("Public address (optional)");
    expect(field.getAttribute("aria-invalid")).toBe("true");
    await waitFor(() => {
      expect(document.activeElement).toBe(field);
    });
    expect(screen.queryByLabelText("Password")).toBeNull();
    expect(bodies).toHaveLength(0);
  });

  test("422 VALIDATION_ERROR on publicUrl lands on the field", async () => {
    serveStatus();
    const bodies = captureSetup(() =>
      errorEnvelope("VALIDATION_ERROR", 422, "req-setup-url", {
        details: { fields: ["publicUrl"] },
      }),
    );
    const { user } = await renderSetup();

    await typeAddress(user, "https://files.example.com");
    await fillAdmin(user);
    await user.click(await submitButton());

    // The refused field is on the first step: the wizard goes back to it.
    const field = await screen.findByLabelText("Public address (optional)");
    await waitFor(() => {
      expect(field.getAttribute("aria-invalid")).toBe("true");
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(field);
    });
    expect(screen.getByText(INVALID_ADDRESS)).toBeDefined();
    expect(bodies).toHaveLength(1);
  });
});

describe("component_setup_password_policy_from_setup_status", () => {
  test("the hint and the client check follow passwordMinLength from /setup/status", async () => {
    server.use(
      http.get(STATUS_URL, async () => {
        await delay(300);
        return HttpResponse.json({ setupCompleted: false, passwordMinLength: 12 });
      }),
    );
    const bodies = captureSetup(() => new HttpResponse(null, { status: 500 }));
    const { user } = await renderSetup();

    await toAdminStep(user);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Complete setup" }).disabled).toBe(
      true,
    );
    expect(await screen.findByText("Use at least 12 characters.")).toBeDefined();

    await user.click(screen.getByRole("button", { name: "Back" }));
    await fillAdmin(user, { ...ADMIN, password: "short-pass" });
    await user.click(await submitButton());

    const password = screen.getByLabelText("Password");
    await waitFor(() => {
      expect(password.getAttribute("aria-invalid")).toBe("true");
    });
    expect(screen.getAllByText("Use at least 12 characters.")).toHaveLength(2);
    expect(bodies).toEqual([]);
  });

  test("a failed status request shows the generic mapped error with its request id and can be retried", async () => {
    let calls = 0;
    server.use(
      http.get(STATUS_URL, () => {
        calls += 1;
        return calls === 1
          ? errorEnvelope("SETUP_STATUS_FROM_THE_FUTURE", 500, "req-status")
          : HttpResponse.json({ setupCompleted: false, passwordMinLength: 10 });
      }),
    );
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const { user } = await renderSetup();

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Palmyra couldn't complete this action.");
    expect(alert.textContent).toContain("Error code: SETUP_STATUS_FROM_THE_FUTURE");
    expect(alert.textContent).toContain("Request ID: req-status");
    await user.click(screen.getByRole("button", { name: "Try again" }));

    await toAdminStep(user);
    expect(await screen.findByText("Use at least 10 characters.")).toBeDefined();
    await submitButton();
  });

  test("a status that already reports completion reconciles instead of offering the form", async () => {
    serveStatus({ setupCompleted: true });
    const { onSetupFinished, user } = await renderSetup();

    await waitFor(() => {
      expect(onSetupFinished).toHaveBeenCalledTimes(1);
    });
    await toAdminStep(user);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Complete setup" }).disabled).toBe(
      true,
    );
  });
});

describe("component_setup_maps_error_codes", () => {
  test.each([
    ["USER_USERNAME_TAKEN", 409, "Username", "This username is already in use."],
    ["USER_EMAIL_TAKEN", 409, "Email", "This email address is already in use."],
    [
      "PASSWORD_POLICY_VIOLATION",
      422,
      "Password",
      "The password doesn't meet this instance's requirements.",
    ],
  ])("%s marks the %s field with the mapped message", async (code, status, label, text) => {
    serveStatus();
    captureSetup(() => errorEnvelope(code, status, "req-field", { message: SERVER_PROSE }));
    const { user, onSetupFinished } = await renderSetup();

    await fillAdmin(user);
    await user.click(await submitButton());

    const field = screen.getByLabelText(label);
    await waitFor(() => {
      expect(field.getAttribute("aria-invalid")).toBe("true");
    });
    const help = document.getElementById(
      field.getAttribute("aria-describedby")?.split(" ")[0] ?? "",
    );
    expect(help?.textContent).toBe(text);
    expect(document.body.textContent).not.toContain(SERVER_PROSE);
    expect(onSetupFinished).not.toHaveBeenCalled();
  });

  test("VALIDATION_ERROR marks every field named in details.fields", async () => {
    serveStatus();
    captureSetup(() =>
      HttpResponse.json(
        {
          error: {
            code: "VALIDATION_ERROR",
            message: SERVER_PROSE,
            requestId: "req-422",
            details: { fields: ["email", "locale", "notAField"] },
          },
        },
        { status: 422, headers: { "X-Request-Id": "req-422" } },
      ),
    );
    const { user } = await renderSetup();

    await fillAdmin(user);
    await user.click(await submitButton());

    // The first refused field leads: the wizard returns to the instance step.
    const language = await screen.findByLabelText("Language");
    await waitFor(() => {
      expect(language.getAttribute("aria-invalid")).toBe("true");
    });
    expect(screen.getAllByText("Check this value.")).toHaveLength(1);
    expect(document.body.textContent).not.toContain(SERVER_PROSE);

    // The administrator step still shows its own refused field.
    await user.click(screen.getByRole("button", { name: "Next" }));
    await screen.findByRole("heading", { level: 2, name: "Administrator account" });
    expect(screen.getByLabelText("Email").getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByLabelText("Username").getAttribute("aria-invalid")).toBe("false");
    expect(screen.getAllByText("Check this value.")).toHaveLength(1);
  });

  test("an unexpected failure shows the generic mapped alert with the request id and keeps the input", async () => {
    serveStatus();
    captureSetup(() => errorEnvelope("INTERNAL_ERROR", 500, "req-boom", { message: SERVER_PROSE }));
    const { user } = await renderSetup();

    await fillAdmin(user);
    await user.click(await submitButton());

    const alert = await screen.findByRole("alert");
    expect(within(alert).getByText(/Palmyra ran into an unexpected problem/)).toBeDefined();
    expect(alert.textContent).toContain("Request ID: req-boom");
    expect(document.body.textContent).not.toContain(SERVER_PROSE);
    expect(screen.getByLabelText<HTMLInputElement>("Password").value).toBe(ADMIN.password);
  });

  test("SETUP_ALREADY_COMPLETED hands control back to routing instead of retrying setup", async () => {
    serveStatus();
    const bodies = captureSetup(() => errorEnvelope("SETUP_ALREADY_COMPLETED", 409, "req-409"));
    const { user, onSetupFinished } = await renderSetup();

    await fillAdmin(user);
    await user.click(await submitButton());

    await waitFor(() => {
      expect(onSetupFinished).toHaveBeenCalledTimes(1);
    });
    expect(await screen.findByText("This Palmyra instance has already been set up.")).toBeDefined();
    expect(bodies).toHaveLength(1);
  });
});

describe("component_setup_wizard_two_steps", () => {
  test("Next checks only the instance step; Enter moves on; the focus lands on the new step", async () => {
    serveStatus();
    const bodies = captureSetup(() => new HttpResponse(null, { status: 500 }));
    const { user } = await renderSetup();

    const steps = document.querySelectorAll(".ant-steps-item");
    expect([...steps].map((item) => item.textContent)).toEqual([
      "Instance",
      "Administrator account",
    ]);
    expect(steps[0]?.classList.contains("ant-steps-item-process")).toBe(true);

    const name = screen.getByLabelText("Instance name");
    await user.clear(name);
    await user.click(screen.getByRole("button", { name: "Next" }));
    expect(await screen.findByText("This field is required.")).toBeDefined();
    await waitFor(() => {
      expect(document.activeElement).toBe(name);
    });
    // Admin fields are not checked yet, and nothing is sent.
    expect(screen.queryByLabelText("Password")).toBeNull();

    await user.type(name, "Acme Files{Enter}");
    const heading = await screen.findByRole("heading", { level: 2, name: "Administrator account" });
    await waitFor(() => {
      expect(document.activeElement).toBe(heading);
    });
    expect(
      document.querySelectorAll(".ant-steps-item")[1]?.classList.contains("ant-steps-item-process"),
    ).toBe(true);
    expect(bodies).toHaveLength(0);
  });

  test("Back keeps everything typed on both steps, and setup sends one request at the end", async () => {
    serveStatus();
    const bodies = captureSetup(() =>
      HttpResponse.json(
        {
          user: { id: "u1", username: "ada", email: "ada@example.test", role: "admin" },
          mustChangePassword: false,
        },
        { status: 201 },
      ),
    );
    const { user, onSetupFinished } = await renderSetup();

    await user.clear(screen.getByLabelText("Instance name"));
    await user.type(screen.getByLabelText("Instance name"), "Acme Files");
    await fillAdmin(user);

    const back = screen.getByRole("button", { name: "Back" });
    await user.click(back);
    const instance = await screen.findByRole("heading", { level: 2, name: "Instance" });
    // Regression: the Back element must not live on as the Next submit button,
    // or a real click submits the form and jumps forward again.
    expect(back.isConnected).toBe(false);
    expect(screen.getByRole("button", { name: "Next" })).not.toBe(back);
    await waitFor(() => {
      expect(document.activeElement).toBe(instance);
    });
    expect(screen.getByLabelText<HTMLInputElement>("Instance name").value).toBe("Acme Files");

    await toAdminStep(user);
    expect(screen.getByLabelText<HTMLInputElement>("Email").value).toBe(ADMIN.email);
    expect(screen.getByLabelText<HTMLInputElement>("Password").value).toBe(ADMIN.password);
    await user.click(await submitButton());

    await waitFor(() => {
      expect(onSetupFinished).toHaveBeenCalledTimes(1);
    });
    expect(bodies).toEqual([
      { appName: "Acme Files", ...ADMIN, locale: "en-US", publicUrl: PAGE_ORIGIN },
    ]);
  });

  test("the buttons sit in the shared action row: Back first, the main action at the end", async () => {
    serveStatus();
    const { user } = await renderSetup();

    const next = screen.getByRole("button", { name: "Next" });
    // FormActions: the right-aligned action row used across the app.
    expect(next.parentElement?.className).toContain("ant-flex-justify-flex-end");
    expect(next.parentElement?.parentElement?.className).toContain("ant-flex-justify-flex-end");

    await toAdminStep(user);
    const back = screen.getByRole("button", { name: "Back" });
    const done = screen.getByRole("button", { name: "Complete setup" });
    expect(back.parentElement).toBe(done.parentElement);
    expect(back.nextElementSibling).toBe(done);
    expect(back.getAttribute("type")).toBe("button");
    expect(done.getAttribute("type")).toBe("submit");
  });
});

describe("component_setup_code", () => {
  test("without a required code the field is not shown and no code is sent", async () => {
    serveStatus();
    const bodies = captureSetup(() => HttpResponse.json({}, { status: 201 }));
    const { user } = await renderSetup();

    expect(screen.queryByLabelText("Setup code")).toBeNull();
    await fillAdmin(user);
    await user.click(await submitButton());
    await waitFor(() => {
      expect(bodies).toHaveLength(1);
    });
    expect(bodies[0]).not.toHaveProperty("setupCode");
  });

  test("a required code comes first, is checked on Next and is sent trimmed", async () => {
    serveStatus({ setupCompleted: false, passwordMinLength: 8, setupCodeRequired: true });
    const bodies = captureSetup(() => HttpResponse.json({}, { status: 201 }));
    const { user } = await renderSetup();

    const code = await screen.findByLabelText("Setup code");
    await waitFor(() => {
      expect(document.activeElement).toBe(code);
    });
    await user.click(screen.getByRole("button", { name: "Next" }));
    expect(await screen.findByText("This field is required.")).toBeDefined();
    expect(screen.queryByRole("heading", { level: 2, name: "Administrator account" })).toBeNull();

    await user.type(code, " abcd-efgh-jkmn ");
    await fillAdmin(user);
    await user.click(await submitButton());
    await waitFor(() => {
      expect(bodies).toHaveLength(1);
    });
    expect(bodies[0]).toMatchObject({ setupCode: "abcd-efgh-jkmn" });
  });

  test("403 SETUP_CODE_INVALID takes the user back to the code field", async () => {
    serveStatus({ setupCompleted: false, passwordMinLength: 8, setupCodeRequired: true });
    captureSetup(() => errorEnvelope("SETUP_CODE_INVALID", 403, "req-setup-code"));
    const { user } = await renderSetup();

    await user.type(await screen.findByLabelText("Setup code"), "WRONG-CODE-0000");
    await fillAdmin(user);
    await user.click(await submitButton());

    expect(
      await screen.findByText(
        "The setup code is wrong. Find it in the server log, for example with docker logs palmyra.",
      ),
    ).toBeDefined();
    expect(screen.getByRole("heading", { level: 2, name: "Instance" })).toBeDefined();
  });
});
