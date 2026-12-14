import { afterEach, describe, expect, test } from "vitest";
import {
  configuredPublicUrl,
  isPublicOriginInput,
  normalizeOriginInput,
  localAppUrl,
  publicAppUrl,
  resetPublicUrl,
  setPublicUrl,
} from "./publicOrigin";

afterEach(() => {
  resetPublicUrl();
  document.head.querySelectorAll("base").forEach((element) => {
    element.remove();
  });
});

describe("publicAppUrl", () => {
  test("without a public address the link uses this page's origin and base path", () => {
    expect(
      publicAppUrl("/s/abc", {
        publicUrl: null,
        origin: "http://192.168.1.50:5487",
        baseURI: "http://192.168.1.50:5487/palmyra/",
      }),
    ).toBe("http://192.168.1.50:5487/palmyra/s/abc");
    expect(
      publicAppUrl("r/abc", {
        publicUrl: null,
        origin: "http://192.168.1.50:5487",
        baseURI: "http://192.168.1.50:5487/",
      }),
    ).toBe("http://192.168.1.50:5487/r/abc");
  });

  test("a public address wins over the local origin and already carries any base path", () => {
    expect(
      publicAppUrl("/s/abc", {
        publicUrl: "https://files.example.com",
        origin: "http://192.168.1.50:5487",
        baseURI: "http://192.168.1.50:5487/palmyra/",
      }),
    ).toBe("https://files.example.com/s/abc");
    expect(publicAppUrl("/r/x", { publicUrl: "https://example.com/palmyra/" })).toBe(
      "https://example.com/palmyra/r/x",
    );
  });

  test("the address recorded from the bootstrap is the default", () => {
    expect(publicAppUrl("/s/a")).toBe(`${window.location.origin}/s/a`);
    setPublicUrl("https://files.example.com/");
    expect(configuredPublicUrl()).toBe("https://files.example.com");
    expect(publicAppUrl("/s/a")).toBe("https://files.example.com/s/a");
    setPublicUrl("  ");
    expect(configuredPublicUrl()).toBeNull();
    setPublicUrl("https://files.example.com");
    setPublicUrl(null);
    expect(publicAppUrl("/s/a")).toBe(`${window.location.origin}/s/a`);
  });

  test("a page opened for oneself stays on this origin even with a public address", () => {
    setPublicUrl("https://files.example.com");
    expect(
      localAppUrl("/r/abc", {
        origin: "http://192.168.1.50:5487",
        baseURI: "http://192.168.1.50:5487/palmyra/",
      }),
    ).toBe("http://192.168.1.50:5487/palmyra/r/abc");
    expect(localAppUrl("/r/abc")).toBe(`${window.location.origin}/r/abc`);
    expect(publicAppUrl("/r/abc")).toBe("https://files.example.com/r/abc");
  });

  test("the local fallback follows the document <base href>", () => {
    const base = document.createElement("base");
    base.href = "/palmyra/";
    document.head.append(base);
    expect(publicAppUrl("/s/a")).toBe(`${window.location.origin}/palmyra/s/a`);
  });
});

describe("isPublicOriginInput", () => {
  test.each([
    "https://files.example.com",
    "https://files.example.com/",
    "https://files.example.com:8443",
    "http://localhost:5487",
    "http://127.0.0.1:5487",
    "http://[::1]:5487",
    "http://192.168.1.50:5487",
    "http://10.0.0.7",
    "http://nas:5487",
    "http://nas.lan",
    "http://files.home.arpa",
  ])("accepts %s", (value) => {
    expect(isPublicOriginInput(value)).toBe(true);
  });

  test.each([
    "",
    "files.example.com",
    "http://files.example.com",
    "http://8.8.8.8",
    "https://files.example.com:0",
    "https://files.example.com/palmyra",
    "https://files.example.com/?a=1",
    "https://files.example.com/#top",
    "https://user:pw@files.example.com",
    "ftp://files.example.com",
    "https://files example.com",
  ])("rejects %s", (value) => {
    expect(isPublicOriginInput(value)).toBe(false);
  });

  test("normalizes spaces and trailing slashes", () => {
    expect(normalizeOriginInput(" https://files.example.com// ")).toBe("https://files.example.com");
  });
});
