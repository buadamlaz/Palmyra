import { act, render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { bumpBrandingRevision } from "../../shared/api/brandingRevision";
import { bootstrapFixture } from "../../test/bootFixtures";
import { BootStateContext } from "./bootState";
import { DocumentFavicon, FAVICON_LINK_ATTRIBUTE } from "./DocumentFavicon";

function renderFavicon(faviconUrl: string | null) {
  const tree = (url: string | null) => (
    <BootStateContext value={{ bootstrap: bootstrapFixture({ faviconUrl: url }), me: null }}>
      <DocumentFavicon />
    </BootStateContext>
  );
  const view = render(tree(faviconUrl));
  return {
    ...view,
    update: (url: string | null) => {
      view.rerender(tree(url));
    },
  };
}

const links = () => document.head.querySelectorAll<HTMLLinkElement>('link[rel~="icon"]');

afterEach(() => {
  for (const link of links()) {
    link.remove();
  }
});

test("points the tab icon at the instance favicon", () => {
  renderFavicon("/api/v1/public/branding/favicon");

  expect(links()).toHaveLength(1);
  expect(links()[0]?.getAttribute("href")).toBe("/api/v1/public/branding/favicon");
});

test("a changed logo refreshes the tab icon without a reload", () => {
  renderFavicon("/api/v1/public/branding/favicon");

  act(() => {
    bumpBrandingRevision(1_700_000_000_000);
  });

  expect(links()).toHaveLength(1);
  expect(links()[0]?.getAttribute("href")).toBe("/api/v1/public/branding/favicon?v=1700000000000");
});

test("a disabled favicon removes the link", () => {
  const view = renderFavicon("/api/v1/public/branding/favicon");

  view.update(null);

  expect(links()).toHaveLength(0);
});

test("the link the server's shell rendered is updated, not duplicated", () => {
  const shell = document.createElement("link");
  shell.rel = "icon";
  shell.setAttribute("href", "api/v1/public/branding/favicon");
  document.head.append(shell);

  renderFavicon("/api/v1/public/branding/favicon?v=3f2a9c0d");

  expect(links()).toHaveLength(1);
  expect(links()[0]).toBe(shell);
  expect(shell.getAttribute("href")).toBe("/api/v1/public/branding/favicon?v=3f2a9c0d");
  expect(shell.hasAttribute(FAVICON_LINK_ATTRIBUTE)).toBe(true);

  act(() => {
    bumpBrandingRevision(1_700_000_000_000);
  });
  expect(links()).toHaveLength(1);
  // A versioned URL is new already: the tab's revision is not appended.
  expect(shell.getAttribute("href")).toBe("/api/v1/public/branding/favicon?v=3f2a9c0d");
});
