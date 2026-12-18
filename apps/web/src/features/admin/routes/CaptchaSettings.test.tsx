import { act, screen, waitFor, within } from "@testing-library/react";
import { http } from "msw";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { bootHandlers, bootstrapFixture, errorEnvelope } from "../../../test/bootFixtures";
import { defaultSettings } from "../../../test/adminServer";
import { chooseOption, renderAdmin, renderApp } from "../../../test/renderAdmin";
import { resetSessionHarness, stubMatchMedia } from "../../../test/renderSession";
import { server } from "../../../test/server";
import userEvent from "@testing-library/user-event";

type Answer = (answer: string) => void;

let drawn: { sitekey: unknown; callback: Answer }[];

beforeEach(() => {
  stubMatchMedia();
  drawn = [];
  vi.stubGlobal("turnstile", {
    render: (_: HTMLElement, options: Record<string, unknown>) => {
      drawn.push({ sitekey: options.sitekey, callback: options.callback as Answer });
      return String(drawn.length);
    },
    remove: () => undefined,
  });
});

afterEach(() => {
  resetSessionHarness();
  vi.unstubAllGlobals();
});

async function solve(round: number) {
  await waitFor(() => {
    expect(drawn).toHaveLength(round);
  });
  act(() => {
    drawn[round - 1]?.callback(`answer-${String(round)}`);
  });
}

describe("bot protection", () => {
  test("saved keys are proven with their own widget before the forms use them", async () => {
    const { state, user } = renderAdmin("/admin/settings#security");
    const card = await screen.findByTestId("settings-captcha");
    const choice = await within(card).findByRole("combobox", { name: "Service" });
    expect(within(card).queryByLabelText("Site key")).toBeNull();

    await chooseOption(user, choice, "Cloudflare Turnstile");
    const save = within(card).getByRole("button", { name: "Save changes" });
    await user.type(within(card).getByLabelText("Site key"), "site-key_1");
    await user.click(save);
    expect(await within(card).findByText("This field is required.")).toBeDefined();
    expect(state.settingsPatches.captcha).toBeUndefined();

    await user.type(within(card).getByLabelText("Secret key"), "hidden");
    await user.click(save);
    expect(await within(card).findByText("Not active yet")).toBeDefined();
    expect(state.settingsPatches.captcha).toEqual([
      { provider: "turnstile", siteKey: "site-key_1", secretKey: "hidden" },
    ]);

    await solve(1);
    expect(await within(card).findByText("Active")).toBeDefined();
    expect(state.captchaAnswers).toEqual(["answer-1"]);
  });

  test("without a public domain no service can be chosen", async () => {
    const settings = defaultSettings();
    settings.captcha.publicOrigin = null;
    renderAdmin("/admin/settings#security", { settings });
    const card = await screen.findByTestId("settings-captcha");
    const choice = await within(card).findByRole("combobox", { name: "Service" });
    expect(choice).toHaveProperty("disabled", true);
    expect(within(card).getByText(/Works only on a public domain/)).toBeDefined();
  });

  test("the sign-in form waits for the check and asks again after a refusal", async () => {
    const answers: (string | null)[] = [];
    server.use(
      ...bootHandlers({
        bootstrap: bootstrapFixture({
          captcha: {
            provider: "turnstile",
            siteKey: "site-key_1",
            login: true,
            passwordReset: true,
            receive: true,
            sharePassword: false,
          },
        }),
      }).handlers,
      http.post("*/api/v1/auth/login", ({ request }) => {
        answers.push(request.headers.get("X-Captcha-Token"));
        return errorEnvelope("CAPTCHA_FAILED", 403, "req-captcha");
      }),
    );
    renderApp("/login");
    const user = userEvent.setup({ delay: null });
    await user.type(await screen.findByLabelText("Email or username"), "ada");
    await user.type(screen.getByLabelText("Password"), "correct horse battery");
    const submit = screen.getByRole("button", { name: "Sign in" });

    await user.click(submit);
    expect(await screen.findByText("Complete the bot check.")).toBeDefined();
    expect(answers).toEqual([]);

    await solve(1);
    await user.click(submit);
    expect(await screen.findByText(/The bot check wasn't passed/)).toBeDefined();
    expect(answers).toEqual(["answer-1"]);
    // An answer counts once: a fresh box is drawn.
    await solve(2);
  });
});
