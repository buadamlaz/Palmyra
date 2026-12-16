// @vitest-environment-options {"url": "http://192.168.1.50:5487/"}
// This page is open on a private IP address: allowing only other addresses
// would cut it off, so the form asks first.
import { screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { defaultSettings } from "../../../test/adminServer";
import {
  allowsHost,
  isAllowedNetwork,
  isLocalStyleHostname,
} from "../components/NetworkSettingsForm";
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
const ipsField = () => within(network()).getByRole("combobox", { name: "Allowed IP addresses" });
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

describe("fewer allowed addresses from a local address", () => {
  test("the page really is on the private address", () => {
    expect(window.location.origin).toBe(LAN_ORIGIN);
  });

  test("asks first; cancel sends nothing and every address stays allowed", async () => {
    const { state, user } = await openNetwork();

    await user.type(ipsField(), "100.100.53.0/24,");
    await user.click(saveButton());

    const dialog = await findDialog(TITLE);
    expect(within(dialog).getByText(new RegExp(`connected through ${LAN_ORIGIN}`))).toBeDefined();
    expect(within(dialog).getByText(/PALMYRA_ALLOWED_IPS=0\.0\.0\.0\/0/)).toBeDefined();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await expectNoDialog();
    expect(state.settingsPatches.network).toBeUndefined();
    expect(state.settings.network.allowedIps).toEqual([]);

    await user.click(saveButton());
    const again = await findDialog(TITLE);
    await user.click(within(again).getByRole("button", { name: "Save anyway" }));

    await waitFor(() => {
      expect(state.settingsPatches.network).toEqual([{ allowedIps: ["100.100.53.0/24"] }]);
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

    await user.type(ipsField(), "100.100.53.0/24,");
    await user.click(saveButton());

    const dialog = await findDialog(TITLE);
    expect(
      within(dialog).getByText(/through the public address \(https:\/\/files\.example\.com\)/),
    ).toBeDefined();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await expectNoDialog();
    expect(state.settingsPatches.network).toBeUndefined();
  });

  test("allowing the network this page is on saves without asking", async () => {
    const { state, user } = await openNetwork();

    await user.type(ipsField(), "192.168.1.0/24,");
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ allowedIps: ["192.168.1.0/24"] }]);
    await expectNoDialog();
  });

  test("an unrelated change while the address stays allowed saves without asking", async () => {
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

describe("extra local names that may belong to someone else", () => {
  test("local-style names need no warning, others do and still save", async () => {
    const { state, user } = await openNetwork({
      settings: withNetwork({
        publicUrl: "https://files.example.com",
        effectivePublicUrl: "https://files.example.com",
      }),
    });
    const names = within(network()).getByRole("combobox", { name: "Extra local names" });

    await user.type(names, "palmyra.lan,nas,box.home.arpa,nas.example.com,");
    expect(within(network()).queryByTestId("network-foreign-names")).toBeNull();

    await user.type(names, "evil.com,");
    const warning = await within(network()).findByTestId("network-foreign-names");
    expect(within(warning).getByText(/Not a typical local name: evil\.com\./)).toBeDefined();

    await user.click(saveButton());
    await waitFor(() => {
      expect(state.settingsPatches.network).toEqual([
        {
          lanHostnames: ["palmyra.lan", "nas", "box.home.arpa", "nas.example.com", "evil.com"],
        },
      ]);
    });
  });
});

describe("isLocalStyleHostname", () => {
  test.each([
    ["nas", null, true],
    ["palmyra.lan", null, true],
    ["printer.local", null, true],
    ["box.home.arpa", null, true],
    ["svc.internal", null, true],
    ["app.localhost", null, true],
    ["evil.com", null, false],
    ["nas.example.com", "files.example.com", true],
    ["example.com", "files.example.com", true],
    ["nas.example.com", "example.com", true],
    ["nas.other.com", "files.example.com", false],
    ["notexample.com", "files.example.com", false],
  ])("%s with public host %s -> %s", (name, host, expected) => {
    expect(isLocalStyleHostname(name, host)).toBe(expected);
  });
});

describe("isAllowedNetwork", () => {
  test.each([
    ["192.168.1.0/24", true],
    ["100.100.53.10", true],
    ["0.0.0.0/0", true],
    ["fd00::/8", true],
    ["::/0", true],
    ["2001:db8::1", true],
    ["192.168.1.0/33", false],
    ["256.1.1.1", false],
    ["192.168.1", false],
    ["fd00::/129", false],
    ["nas.lan", false],
    ["10.0.0.0/8/8", false],
    ["", false],
  ])("%s -> %s", (value, expected) => {
    expect(isAllowedNetwork(value)).toBe(expected);
  });
});

describe("allowsHost", () => {
  test.each([
    [[], "203.0.113.9", true],
    [["192.168.1.0/24"], "192.168.1.50", true],
    [["192.168.1.1/24"], "192.168.1.200", true],
    [["192.168.1.0/24"], "192.168.2.1", false],
    [["100.100.53.0/24", "192.168.1.0/24"], "100.100.53.10", true],
    [["100.100.53.10"], "100.100.53.10", true],
    [["100.100.53.10"], "100.100.53.11", false],
    [["0.0.0.0/0"], "8.8.8.8", true],
    [["192.168.1.0/24"], "[fd00::1]", false],
    [["::/0"], "[fd00::1]", true],
  ])("%j allows %s -> %s", (networks, host, expected) => {
    expect(allowsHost(networks, host)).toBe(expected);
  });
});
