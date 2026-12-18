import { theme, Typography } from "antd";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { CaptchaProvider } from "./context";
import { pageAllows, showWidget } from "./providers";

/** The boxes' own heights, kept free so the form does not jump. */
const HEIGHT: Readonly<Record<CaptchaProvider, number>> = { turnstile: 65, recaptcha: 78 };

/** The colours inside Google's box. */
const RECAPTCHA_SURFACE = { light: "#f9f9f9", dark: "#222222" } as const;

interface CaptchaWidgetProps {
  provider: CaptchaProvider;
  siteKey: string;
  /** The answer, or `null` once it expired. */
  onAnswer: (answer: string | null) => void;
}

/** The provider's visible box, in a frame that matches the form's fields. */
export function CaptchaWidget({ provider, siteKey, onAnswer }: CaptchaWidgetProps) {
  const { t, i18n } = useTranslation("common");
  const { token } = theme.useToken();
  const holder = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(false);
  const language = i18n.language;
  // The box is drawn again when the page changes between light and dark.
  const surface = token.colorBgContainer;
  const answered = useEffectEvent(onAnswer);

  useEffect(() => {
    const parent = holder.current;
    if (parent === null) {
      return;
    }
    let gone = false;
    let remove: () => void = () => undefined;
    const dark = document.documentElement.dataset.theme === "dark";
    const container = document.createElement("div");
    if (provider === "turnstile") {
      // Turnstile draws square corners: its line hides under the frame's.
      container.style.margin = "-1px";
      container.style.width = "calc(100% + 2px)";
      container.style.flexShrink = "0";
    } else {
      // reCAPTCHA has a fixed size: the box continues in its colour.
      container.style.colorScheme = "light";
      parent.style.background = dark ? RECAPTCHA_SURFACE.dark : RECAPTCHA_SURFACE.light;
    }
    parent.append(container);
    const fail = () => {
      if (!gone) {
        answered(null);
        setFailed(true);
      }
    };
    const start = async () => {
      if (!pageAllows(provider)) {
        fail();
        return;
      }
      remove = await showWidget(
        provider,
        container,
        {
          siteKey,
          theme: dark ? "dark" : "light",
          language,
          onAnswer: (answer) => {
            if (!gone) {
              setFailed(false);
              answered(answer);
            }
          },
          onFailure: fail,
        },
        () => gone,
      );
      if (gone) {
        remove();
      }
    };
    start().catch(fail);
    return () => {
      gone = true;
      remove();
      container.remove();
    };
  }, [provider, siteKey, language, surface]);

  return (
    <div role="group" aria-label={t("captcha.label")} data-testid="captcha">
      <div
        ref={holder}
        style={{
          display: "flex",
          justifyContent: "center",
          minHeight: HEIGHT[provider],
          overflow: "hidden",
          borderRadius: token.borderRadiusLG,
          border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorder}`,
        }}
      />
      {failed ? (
        <Typography.Text type="danger" role="alert" style={{ fontSize: token.fontSizeSM }}>
          {t("captcha.unavailable")}
        </Typography.Text>
      ) : null}
    </div>
  );
}
