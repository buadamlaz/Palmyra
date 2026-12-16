import { screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { defaultSettings } from "../../../test/adminServer";
import { errorEnvelope } from "../../../test/bootFixtures";
import { expectNoDialog, findDialog, renderAdmin } from "../../../test/renderAdmin";
import { resetSessionHarness, stubMatchMedia } from "../../../test/renderSession";

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  resetSessionHarness();
  vi.restoreAllMocks();
});

const network = () => screen.getByTestId("settings-network");
const urlField = () => within(network()).getByLabelText<HTMLInputElement>("Public URL");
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

describe("public address settings", () => {
  test("loads into the General group with local access on and the extra names visible", async () => {
    await openNetwork();

    expect(
      within(network()).getByRole("heading", { level: 3, name: "Public address" }),
    ).toBeDefined();
    expect(urlField().value).toBe("");
    expect(urlField().disabled).toBe(false);
    expect(
      within(network()).getByText("Share, email and SSO links are built with this address."),
    ).toBeDefined();
    expect(ipsField()).toHaveProperty("disabled", false);
    expect(within(network()).getByRole("combobox", { name: "Extra local names" })).toBeDefined();
    expect(within(network()).queryByTestId("network-proxy-hint")).toBeNull();
    expect(saveButton()).toHaveProperty("disabled", true);
  });

  test("a locked address shows the environment value read-only and sends no publicUrl", async () => {
    const { state, user } = await openNetwork({
      settings: withNetwork({
        publicUrlLocked: true,
        publicUrl: null,
        effectivePublicUrl: "https://env.example.com",
      }),
    });

    expect(urlField().value).toBe("https://env.example.com");
    expect(urlField().disabled).toBe(true);
    expect(
      within(network()).getByText("Set by PALMYRA_BASE_URL in the server environment."),
    ).toBeDefined();
    expect(within(network()).getByTestId("network-proxy-hint")).toBeDefined();

    await user.type(ipsField(), "100.100.53.0/24,");
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ allowedIps: ["100.100.53.0/24"] }]);
  });

  test("saving the address goes through recent authentication and replays once", async () => {
    const { state, user } = await openNetwork({ recentAuth: true });

    await user.type(urlField(), "https://files.example.com/");
    await user.click(saveButton());

    const challenge = await findDialog("Confirm it's you");
    expect(urlField().value).toBe("https://files.example.com/");
    await user.type(within(challenge).getByLabelText("Password"), "correct horse");
    await user.click(within(challenge).getByRole("button", { name: "Confirm" }));

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([
      { publicUrl: "https://files.example.com" },
      { publicUrl: "https://files.example.com" },
    ]);
    expect(state.settings.network.publicUrl).toBe("https://files.example.com");
    expect(urlField().value).toBe("https://files.example.com");
    expect(within(network()).getByTestId("network-proxy-hint")).toBeDefined();
    await expectNoDialog();
  });

  test("clearing the address sends null", async () => {
    const { state, user } = await openNetwork({
      settings: withNetwork({
        publicUrl: "https://files.example.com",
        effectivePublicUrl: "https://files.example.com",
        trustProxyConfigured: true,
      }),
    });

    expect(within(network()).queryByTestId("network-proxy-hint")).toBeNull();
    await user.clear(urlField());
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ publicUrl: null }]);
  });

  test.each(["https://files.example.com/palmyra", "http://files.example.com"])(
    "%s (a path, or plain http on the internet) is refused before anything is sent",
    async (address) => {
      const { state, user } = await openNetwork();

      await user.type(urlField(), address);
      await user.click(saveButton());

      expect(
        await within(network()).findByText(
          "Enter an address without a path, such as https://files.example.com. Plain http is allowed only on the local network.",
        ),
      ).toBeDefined();
      expect(state.settingsPatches.network).toBeUndefined();
    },
  );

  test("plain http on a private address is accepted", async () => {
    const { state, user } = await openNetwork();

    await user.type(urlField(), "http://192.168.1.50:5487");
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ publicUrl: "http://192.168.1.50:5487" }]);
  });

  test("409 PUBLIC_URL_LOCKED is shown on the field", async () => {
    const { user } = await openNetwork({
      failures: {
        "patch-network": () =>
          errorEnvelope("PUBLIC_URL_LOCKED", 409, "req-locked", {
            message: "PALMYRA_BASE_URL decides the public address",
          }),
      },
    });

    await user.type(urlField(), "https://files.example.com");
    await user.click(saveButton());

    expect(
      await within(network()).findByText(
        "The public address is set by PALMYRA_BASE_URL and can't be changed here.",
      ),
    ).toBeDefined();
    expect(within(network()).queryByText("Settings saved.")).toBeNull();
  });

  test("422 SETTING_VALUE_INVALID maps details.key to its field", async () => {
    const { user } = await openNetwork({
      failures: {
        "patch-network": () =>
          errorEnvelope("SETTING_VALUE_INVALID", 422, "req-invalid", {
            message: "lan_hostnames: too many",
            details: { key: "lanHostnames", max: 10 },
          }),
      },
    });

    await user.type(
      within(network()).getByRole("combobox", { name: "Extra local names" }),
      "palmyra.lan,",
    );
    await user.click(saveButton());

    expect(await within(network()).findByText("Must be at most 10.")).toBeDefined();
  });

  test("limiting the IP addresses keeps the extra names and sends only the list", async () => {
    const { state, user } = await openNetwork({
      settings: withNetwork({ lanHostnames: ["palmyra.lan"] }),
    });

    expect(within(network()).getByText("palmyra.lan")).toBeDefined();
    await user.type(ipsField(), "100.100.53.0/24,");
    expect(within(network()).getByRole("combobox", { name: "Extra local names" })).toBeDefined();
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ allowedIps: ["100.100.53.0/24"] }]);
  });

  test("allowed addresses set by the environment are read-only with their own hint", async () => {
    await openNetwork({
      settings: withNetwork({ allowedIpsLocked: true, allowedIps: ["192.168.1.0/24"] }),
    });

    expect(ipsField()).toHaveProperty("disabled", true);
    expect(within(network()).getByText("192.168.1.0/24")).toBeDefined();
    expect(
      within(network()).getByText("Set by PALMYRA_ALLOWED_IPS in the server environment."),
    ).toBeDefined();
    expect(saveButton()).toHaveProperty("disabled", true);
  });

  test("a malformed network is refused before saving", async () => {
    const { state, user } = await openNetwork();

    await user.type(ipsField(), "192.168.1.0/33,");
    await user.click(saveButton());
    expect(await within(network()).findByText("This value isn't valid.")).toBeDefined();
    expect(state.settingsPatches.network).toBeUndefined();
  });

  test("an IP literal is refused as an extra local name", async () => {
    const { state, user } = await openNetwork();
    const names = within(network()).getByRole("combobox", { name: "Extra local names" });

    await user.type(names, "192.168.1.5,");
    await user.click(saveButton());
    expect(await within(network()).findByText("This value isn't valid.")).toBeDefined();
    expect(state.settingsPatches.network).toBeUndefined();
  });

  test("extra local names are sent lower-case", async () => {
    const { state, user } = await openNetwork();
    const names = within(network()).getByRole("combobox", { name: "Extra local names" });

    await user.type(names, "Palmyra.LAN,");
    await user.click(saveButton());

    expect(await within(network()).findByText("Settings saved.")).toBeDefined();
    expect(state.settingsPatches.network).toEqual([{ lanHostnames: ["palmyra.lan"] }]);
  });
});

describe("direction", () => {
  test("the public address reads left to right in every language", async () => {
    await openNetwork();
    expect(urlField().getAttribute("dir")).toBe("ltr");
  });
});

describe("save is on only when there is something to send", () => {
  test("removing an extra name and adding it back is no change", async () => {
    const { state, user } = await openNetwork({
      settings: withNetwork({ lanHostnames: ["nas.lan", "box.lan"] }),
    });
    const close = network().querySelector<HTMLElement>(".ant-tag .ant-tag-close-icon");
    if (close === null) {
      throw new Error("no closable name tag");
    }

    await user.click(close);
    expect(saveButton().hasAttribute("disabled")).toBe(false);
    await user.type(within(network()).getByLabelText("Extra local names"), "nas.lan,");

    expect(saveButton().hasAttribute("disabled")).toBe(true);
    await user.click(saveButton());
    expect(state.settingsPatches.network).toBeUndefined();
  });

  test("a trailing slash on the saved address is no change", async () => {
    const { user } = await openNetwork({
      settings: withNetwork({
        publicUrl: "https://files.example.com",
        effectivePublicUrl: "https://files.example.com",
      }),
    });

    await user.type(urlField(), "/");

    expect(saveButton().hasAttribute("disabled")).toBe(true);
  });
});
