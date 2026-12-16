// @vitest-environment-options {"url": "https://files.example.com/"}
// This page is open on the public address: changing that address would cut
// it off, so the form asks first.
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

const PUBLIC_ORIGIN = "https://files.example.com";
const TITLE = "This address will stop working";

const network = () => screen.getByTestId("settings-network");
const urlField = () => within(network()).getByLabelText<HTMLInputElement>("Public URL");
const ipsField = () => within(network()).getByRole("combobox", { name: "Allowed IP addresses" });
const saveButton = () => within(network()).getByRole("button", { name: "Save changes" });

async function openOnPublic() {
  const settings = defaultSettings();
  Object.assign(settings.network, {
    publicUrl: PUBLIC_ORIGIN,
    effectivePublicUrl: PUBLIC_ORIGIN,
    trustProxyConfigured: true,
  });
  const harness = renderAdmin("/admin/settings#general", { settings });
  await within(await screen.findByTestId("settings-network")).findByLabelText("Public URL");
  return harness;
}

describe("changing the public address while browsing on it", () => {
  test("the page really is on the public address", () => {
    expect(window.location.origin).toBe(PUBLIC_ORIGIN);
  });

  test("asks first; cancel sends nothing, save anyway sends the new address", async () => {
    const { state, user } = await openOnPublic();

    await user.clear(urlField());
    await user.type(urlField(), "https://new.example.com");
    await user.click(saveButton());

    const dialog = await findDialog(TITLE);
    expect(
      within(dialog).getByText(new RegExp(`connected through ${PUBLIC_ORIGIN}`)),
    ).toBeDefined();
    expect(within(dialog).getByText(/Links shared with it stop working/)).toBeDefined();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await expectNoDialog();
    expect(state.settingsPatches.network).toBeUndefined();

    await user.click(saveButton());
    const again = await findDialog(TITLE);
    await user.click(within(again).getByRole("button", { name: "Save anyway" }));

    await waitFor(() => {
      expect(state.settingsPatches.network).toEqual([{ publicUrl: "https://new.example.com" }]);
    });
    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
  });

  test("limiting the IP addresses keeps the public address, so it saves without asking", async () => {
    const { state, user } = await openOnPublic();

    await user.type(ipsField(), "100.100.53.0/24,");
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ allowedIps: ["100.100.53.0/24"] }]);
    await expectNoDialog();
  });
});
