import { cleanup, configure } from "@testing-library/react";
import { afterAll, afterEach, beforeAll } from "vitest";
import { resetBrandingRevision } from "../shared/api/brandingRevision";
import { resetPublicUrl } from "../shared/api/publicOrigin";
import { server } from "./server";

// jsdom implements neither matchMedia nor ResizeObserver, and Ant Design's
// responsive observer, theme system listener and menu overflow all require
// them. Node-environment test files have no window, so every stub is guarded.
class NoopResizeObserver implements ResizeObserver {
  observe(): void {
    return undefined;
  }

  unobserve(): void {
    return undefined;
  }

  disconnect(): void {
    return undefined;
  }
}

if (typeof window !== "undefined") {
  if (typeof window.matchMedia !== "function") {
    Object.defineProperty(window, "matchMedia", {
      writable: true,
      // A wide desktop window: min-width queries match, so responsive table
      // columns render as on a laptop; a test can stub its own matchMedia.
      value: (query: string) => ({
        matches: query.includes("min-width") && !query.includes("max-width"),
        media: query,
        onchange: null,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
        addListener: () => undefined,
        removeListener: () => undefined,
        dispatchEvent: () => false,
      }),
    });
  }
  if (typeof globalThis.ResizeObserver !== "function") {
    Object.defineProperty(globalThis, "ResizeObserver", {
      writable: true,
      value: NoopResizeObserver,
    });
  }
}

// Ant Design renders slowly under jsdom; the 1 s default for findBy*/waitFor
// fails interaction-heavy tests on loaded machines without a real defect.
configure({ asyncUtilTimeout: 5_000 });

// A request no handler answers fails the test that made it, instead of
// surfacing only as a network error the page may quietly swallow.
const unhandled: string[] = [];

beforeAll(() => {
  server.listen({
    onUnhandledRequest: (request, print) => {
      unhandled.push(`${request.method} ${new URL(request.url).pathname}`);
      // Fail the request at once, as the "error" strategy does, instead of
      // letting it reach the real network.
      print.error();
    },
  });
});

afterEach(() => {
  cleanup();
  server.resetHandlers();
  resetPublicUrl();
  resetBrandingRevision();
  if (unhandled.length > 0) {
    const requests = unhandled.splice(0).join(", ");
    throw new Error(`Unhandled requests: ${requests}`);
  }
});

afterAll(() => {
  server.close();
});
