import { Layout, theme } from "antd";
import type { CSSProperties } from "react";
import { Outlet, useMatches } from "react-router";
import { resolveApiUrl } from "../../shared/api/basePath";
import { useBootState } from "../bootstrap/bootState";
import { AppBrand } from "./AppBrand";

export const AUTH_BACKGROUND_SIZE = "cover";
export const AUTH_BACKGROUND_POSITION = "center center";

export interface AuthLayoutHandle {
  authLayoutWidth?: "default" | "wide";
}

const CARD_WIDTH = { default: 420, wide: 520 } as const;

/** Palmr v3's login backdrop: two soft glows in the brand colour behind a frosted card. */
export const AUTH_GLOW_FALLBACK = "rgba(34, 197, 94, 0.08)";
export const AUTH_GLOW_OPACITY = { light: 0.3, dark: 0.7 } as const;
const CARD_SHADOW = "0 10px 15px -3px rgba(0, 0, 0, 0.1), 0 4px 6px -4px rgba(0, 0, 0, 0.1)";
const CARD_BLUR = "blur(12px)";

function rgbOf(color: string): [number, number, number] | null {
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color.trim())?.[1];
  if (hex === undefined) {
    return null;
  }
  const full = hex.length === 3 ? hex.replace(/./g, "$&$&") : hex;
  const value = Number.parseInt(full, 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

/** `color` (a hex token) at `alpha`, or `fallback` when the token is not a hex colour. */
export function withAlpha(color: string, alpha: number, fallback: string): string {
  const rgb = rgbOf(color);
  return rgb === null ? fallback : `rgba(${rgb.join(", ")}, ${String(alpha)})`;
}

function isDarkSurface(color: string): boolean {
  const rgb = rgbOf(color);
  if (rgb === null) {
    return false;
  }
  const [red, green, blue] = rgb;
  return (red * 299 + green * 587 + blue * 114) / 1000 < 128;
}

const GLOW_SIZE = { width: "140%", height: "140%" } as const;

export function authBackgroundStyle(url: string | null | undefined): CSSProperties {
  if (!url) {
    return {};
  }
  return {
    backgroundImage: `url(${JSON.stringify(resolveApiUrl(url))})`,
    backgroundSize: AUTH_BACKGROUND_SIZE,
    backgroundPosition: AUTH_BACKGROUND_POSITION,
    backgroundRepeat: "no-repeat",
  };
}

function px(value: number): string {
  return `${String(value)}px`;
}

function useCardWidth(): number {
  const matches = useMatches();
  const width = matches.reduce<AuthLayoutHandle["authLayoutWidth"]>(
    (current, match) => (match.handle as AuthLayoutHandle | undefined)?.authLayoutWidth ?? current,
    "default",
  );
  return CARD_WIDTH[width ?? "default"];
}

interface AuthLayoutProps {
  backgroundUrl?: string | null;
}

export function AuthLayout({ backgroundUrl = null }: AuthLayoutProps) {
  const { bootstrap } = useBootState();
  const { token } = theme.useToken();
  const width = useCardWidth();
  const glow: CSSProperties = {
    position: "absolute",
    ...GLOW_SIZE,
    background: `radial-gradient(circle, ${withAlpha(token.colorPrimary, 0.08, AUTH_GLOW_FALLBACK)} 0%, transparent 70%)`,
    opacity: isDarkSurface(token.colorBgContainer)
      ? AUTH_GLOW_OPACITY.dark
      : AUTH_GLOW_OPACITY.light,
    pointerEvents: "none",
  };
  return (
    <Layout
      data-auth-background={backgroundUrl ? "image" : "none"}
      style={{
        position: "relative",
        overflow: "hidden",
        minHeight: "100dvh",
        background: token.colorBgLayout,
        ...authBackgroundStyle(backgroundUrl),
      }}
    >
      <div aria-hidden data-auth-glow="start" style={{ ...glow, top: "-20%", left: "-20%" }} />
      <div aria-hidden data-auth-glow="end" style={{ ...glow, bottom: "-20%", right: "-20%" }} />
      <main
        style={{
          position: "relative",
          zIndex: 1,
          flex: 1,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          paddingBlock: `clamp(${px(token.paddingLG)}, 8vh, ${px(token.paddingXL * 2)})`,
          paddingInline: `clamp(${px(token.padding)}, 4vw, ${px(token.paddingLG)})`,
        }}
      >
        <div
          style={{
            width: "100%",
            maxWidth: width,
            boxSizing: "border-box",
            background: withAlpha(token.colorBgContainer, 0.6, token.colorBgContainer),
            backdropFilter: CARD_BLUR,
            WebkitBackdropFilter: CARD_BLUR,
            borderWidth: token.lineWidth,
            borderStyle: token.lineType,
            borderColor: token.colorBorderSecondary,
            borderRadius: token.borderRadiusLG * 1.5,
            boxShadow: CARD_SHADOW,
            padding: `clamp(${px(token.paddingLG)}, 6vw, ${px(token.paddingXL + token.paddingXS)})`,
          }}
        >
          <AppBrand
            appName={bootstrap.appName}
            logoUrl={bootstrap.logoUrl}
            logoSize={36}
            testId="auth-brand"
            style={{ marginBottom: token.marginXL, minHeight: 36 }}
          />
          <Outlet />
        </div>
      </main>
    </Layout>
  );
}
