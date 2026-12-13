// @vitest-environment-options {"url": "http://192.168.1.50:5487/"}
// This page is open on a private IP address: turning local network access
// off would cut it off, so the form asks first.
import { screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { defaultSettings } from "../../../test/adminServer";
import { expectNoDialog, findDialog, renderAdmin } from "../../../test/renderAdmin";
import { resetSessionHarness, stubMatchMedia } from "../../../test/renderSession";

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  resetSessionHarness();
  vi.restoreAllMocks();
});

const LAN_ORIGIN = "http://192.168.1.50:5487";
const TITLE = "This address will stop working";

const network = () => screen.getByTestId("settings-network");
const lanSwitch = () => within(network()).getByRole("switch", { name: "Local network access" });
const saveButton = () => within(network()).getByRole("button", { name: "Save changes" });

async function openNetwork(options: Parameters<typeof renderAdmin>[1] = {}) {
  const harness = renderAdmin("/admin/settings#general", options);
  await within(await screen.findByTestId("settings-network")).findByLabelText("Public URL");
  return harness;
}

function withNetwork(overrides: Partial<ReturnType<typeof defaultSettings>["network"]>) {
  const settings = defaultSettings();
  Object.assign(settings.network, overrides);
  return settings;
}

describe("local access off from a local address", () => {
  test("the page really is on the private address", () => {
    expect(window.location.origin).toBe(LAN_ORIGIN);
  });

  test("asks first; cancel sends nothing and local access stays on", async () => {
    const { state, user } = await openNetwork();

    await user.click(lanSwitch());
    await user.click(saveButton());

    const dialog = await findDialog(TITLE);
    expect(within(dialog).getByText(new RegExp(`connected through ${LAN_ORIGIN}`))).toBeDefined();
    expect(within(dialog).getByText(/PALMYRA_LAN_ACCESS=on/)).toBeDefined();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await expectNoDialog();
    expect(state.settingsPatches.network).toBeUndefined();
    expect(state.settings.network.lanAccessEnabled).toBe(true);

    await user.click(saveButton());
    const again = await findDialog(TITLE);
    await user.click(within(again).getByRole("button", { name: "Save anyway" }));

    await waitFor(() => {
      expect(state.settingsPatches.network).toEqual([{ lanAccessEnabled: false }]);
    });
    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
  });

  test("with a public address the dialog offers it as the way back in", async () => {
    const { state, user } = await openNetwork({
      settings: withNetwork({
        publicUrl: "https://files.example.com",
        effectivePublicUrl: "https://files.example.com",
      }),
    });

    await user.click(lanSwitch());
    await user.click(saveButton());

    const dialog = await findDialog(TITLE);
    expect(
      within(dialog).getByText(/through the public address \(https:\/\/files\.example\.com\)/),
    ).toBeDefined();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await expectNoDialog();
    expect(state.settingsPatches.network).toBeUndefined();
  });

  test("an unrelated change while local access stays on saves without asking", async () => {
    const { state, user } = await openNetwork();

    await user.type(
      within(network()).getByRole("combobox", { name: "Extra local names" }),
      "palmyra.lan,",
    );
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ lanHostnames: ["palmyra.lan"] }]);
    await expectNoDialog();
  });
});
