import type { CaptchaProvider } from "./context";

export interface WidgetOptions {
  siteKey: string;
  theme: "light" | "dark";
  language: string;
  onAnswer: (answer: string | null) => void;
  onFailure: () => void;
}

interface TurnstileApi {
  render: (container: HTMLElement, options: Record<string, unknown>) => string | undefined;
  remove: (id: string) => void;
}

interface RecaptchaApi {
  ready: (callback: () => void) => void;
  render: (container: HTMLElement, options: Record<string, unknown>) => number;
}

declare global {
  interface Window {
    turnstile?: TurnstileApi;
    grecaptcha?: RecaptchaApi;
  }
}

/** A narrower place gets the compact reCAPTCHA box. */
const RECAPTCHA_WIDTH = 304;
const READY_TIMEOUT_MS = 20_000;

const loading = new Map<string, Promise<void>>();

function metaContent(name: string): string | undefined {
  return document.querySelector<HTMLMetaElement>(`meta[name="${name}"]`)?.content.trim();
}

/** Loads a provider's script once, under the nonce of this document. */
function loadScript(src: string): Promise<void> {
  const known = loading.get(src);
  if (known !== undefined) {
    return known;
  }
  const pending = new Promise<void>((resolve, reject) => {
    const script = document.createElement("script");
    script.src = src;
    script.async = true;
    const nonce = metaContent("csp-nonce");
    if (nonce !== undefined && nonce !== "") {
      // The attribute, not the property: reCAPTCHA copies it to its own script.
      script.setAttribute("nonce", nonce);
    }
    script.onload = () => {
      resolve();
    };
    script.onerror = () => {
      loading.delete(src);
      script.remove();
      reject(new Error("The bot check could not be loaded"));
    };
    document.head.append(script);
  });
  loading.set(src, pending);
  return pending;
}

async function turnstile(): Promise<TurnstileApi> {
  if (window.turnstile === undefined) {
    await loadScript("https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit");
  }
  if (window.turnstile === undefined) {
    throw new Error("Turnstile is missing");
  }
  return window.turnstile;
}

async function recaptcha(language: string): Promise<RecaptchaApi> {
  if (window.grecaptcha === undefined) {
    const hl = encodeURIComponent(language);
    await loadScript(`https://www.google.com/recaptcha/api.js?render=explicit&hl=${hl}`);
  }
  const api = window.grecaptcha;
  if (api === undefined) {
    throw new Error("reCAPTCHA is missing");
  }
  await new Promise<void>((resolve, reject) => {
    const timer = window.setTimeout(() => {
      reject(new Error("reCAPTCHA did not start"));
    }, READY_TIMEOUT_MS);
    api.ready(() => {
      window.clearTimeout(timer);
      resolve();
    });
  });
  // `ready` fills the object it was called on with the rest of the interface.
  return window.grecaptcha ?? api;
}

/**
 * Shows the provider's visible box in `container` and returns what removes it.
 * `cancelled` is asked after the script arrived: the form may be gone by then.
 */
export async function showWidget(
  provider: CaptchaProvider,
  container: HTMLElement,
  options: WidgetOptions,
  cancelled: () => boolean,
): Promise<() => void> {
  const nothing = () => undefined;
  const common = {
    sitekey: options.siteKey,
    theme: options.theme,
    callback: options.onAnswer,
    "expired-callback": () => {
      options.onAnswer(null);
    },
    "error-callback": options.onFailure,
  };
  if (provider === "turnstile") {
    const api = await turnstile();
    if (cancelled()) {
      return nothing;
    }
    const id = api.render(container, {
      ...common,
      size: "flexible",
      language: options.language.toLowerCase(),
      "response-field": false,
    });
    return id === undefined
      ? nothing
      : () => {
          api.remove(id);
        };
  }
  const api = await recaptcha(options.language);
  if (cancelled()) {
    return nothing;
  }
  const room = container.parentElement?.clientWidth ?? 0;
  const compact = room > 0 && room < RECAPTCHA_WIDTH;
  // Its own frame and shadow are cut off; the form draws the frame.
  container.style.clipPath = compact ? "inset(2px 8px 8px 2px)" : "inset(2px 4px 4px 2px)";
  api.render(container, { ...common, size: compact ? "compact" : "normal" });
  return nothing;
}

const RELOADED = "palmyra.captcha.reloaded";

/**
 * A page may only load the provider it was served with. A page opened before
 * the provider was chosen is loaded again, once; `false` when that is
 * happening or did not help.
 */
export function pageAllows(provider: CaptchaProvider): boolean {
  if (metaContent("csp-nonce") === undefined || metaContent("captcha-provider") === provider) {
    window.sessionStorage.removeItem(RELOADED);
    return true;
  }
  if (window.sessionStorage.getItem(RELOADED) === null) {
    window.sessionStorage.setItem(RELOADED, provider);
    window.location.reload();
  }
  return false;
}
