import { theme, type ThemeConfig } from "antd";

type ThemeToken = NonNullable<ThemeConfig["token"]>;

export const THEME_PREFERENCES = ["light", "dark", "system"] as const;

export type ThemePreference = (typeof THEME_PREFERENCES)[number];

export type ResolvedThemeMode = Exclude<ThemePreference, "system">;

export const ACCENT_PRESETS = {
  default: null,
  blue: "#2563eb",
  violet: "#7c3aed",
  emerald: "#047857",
  amber: "#b45309",
  rose: "#e11d48",
  slate: "#475569",
} as const satisfies Readonly<Record<string, `#${string}` | null>>;

export type AccentKey = keyof typeof ACCENT_PRESETS;

export const PALMYRA_PRIMARY_COLOR = "#22812a";

const HEX_COLOR = /^#[0-9a-fA-F]{6}$/;

export interface Appearance {
  preference: ThemePreference;
  accent: AccentKey;
  primaryColor: string | null | undefined;
}

export const DEFAULT_APPEARANCE: Appearance = {
  preference: "system",
  accent: "default",
  primaryColor: undefined,
};

export function safePrimaryColor(value: unknown): string {
  return typeof value === "string" && HEX_COLOR.test(value) ? value : PALMYRA_PRIMARY_COLOR;
}

export function toThemePreference(value: unknown): ThemePreference {
  return THEME_PREFERENCES.find((preference) => preference === value) ?? "system";
}

export function toAccentKey(value: unknown): AccentKey {
  return typeof value === "string" && Object.hasOwn(ACCENT_PRESETS, value)
    ? (value as AccentKey)
    : "default";
}

export interface AccentSwatch {
  key: AccentKey;
  color: string;
}

export function accentSwatches(primaryColor: string | null | undefined): AccentSwatch[] {
  return (Object.keys(ACCENT_PRESETS) as AccentKey[]).map((key) => ({
    key,
    color: ACCENT_PRESETS[key] ?? safePrimaryColor(primaryColor),
  }));
}

/**
 * Palmyra design tokens, light and dark (design package `antd-theme.json`).
 * Brand colours are not here: `colorPrimary` comes from the accent or the
 * instance colour, and the Palmyra green has a lighter dark-mode variant.
 */
const SHARED_TOKENS = {
  fontFamily:
    "Outfit, 'Segoe UI', system-ui, -apple-system, Roboto, 'Noto Sans', 'Noto Sans Arabic', sans-serif",
  fontSize: 14,
  borderRadius: 8,
  borderRadiusSM: 6,
  borderRadiusLG: 12,
  controlHeight: 36,
  controlHeightSM: 28,
  controlHeightLG: 44,
} as const satisfies ThemeToken;

export const PALMYRA_TOKENS = {
  light: {
    ...SHARED_TOKENS,
    colorSuccess: "#15803d",
    // The algorithm derives a grey-green background from this dark seed, and
    // green text on it fails contrast (2.7:1). These are antd's standard pale
    // success tints, like the other status colours get: 5:1 with the text.
    colorSuccessBg: "#f6ffed",
    colorSuccessBorder: "#b7eb8f",
    colorWarning: "#b45309",
    colorError: "#c81e1e",
    colorInfo: "#1d4ed8",
    colorBgBase: "#fcfcfc",
    colorTextBase: "#09090b",
    colorBgContainer: "#ffffff",
    colorBgElevated: "#ffffff",
    colorBgLayout: "#f7f7f8",
    colorBorder: "#d4d4d8",
    colorBorderSecondary: "#e4e4e7",
    colorTextSecondary: "#6a6a73",
    colorFillSecondary: "#f4f4f5",
  },
  dark: {
    ...SHARED_TOKENS,
    colorSuccess: "#4ade80",
    colorWarning: "#fbbf24",
    colorError: "#f87171",
    colorInfo: "#60a5fa",
    colorBgBase: "#0b0b0b",
    colorTextBase: "#fafafa",
    colorBgContainer: "#171717",
    colorBgElevated: "#1d1d20",
    colorBgLayout: "#0b0b0b",
    colorBorder: "#3f3f46",
    colorBorderSecondary: "#2e2e32",
    colorTextSecondary: "#a1a1aa",
    colorFillSecondary: "#27272a",
  },
} as const satisfies Record<ResolvedThemeMode, ThemeToken>;

/**
 * The Palmyra green per mode. Light: white text on #22812a is 4.95:1. Dark:
 * #3fae3a carries dark green text (#052e16, 5.2:1); white on it would fail AA.
 * The dark algorithm darkens `colorPrimary` on buttons (to #399734, 4.01:1),
 * so in dark mode the button colours are given directly: hover #4cbb46
 * (about 5.9:1) and active #3aa535 (about 4.6:1).
 */
export const PALMYRA_GREEN = {
  light: {
    primary: PALMYRA_PRIMARY_COLOR,
    link: "#1b6e22",
    onPrimary: null,
    buttonHover: null,
    buttonActive: null,
    primaryBg: "#ecf7ec",
    primaryBgHover: "#dcefdb",
  },
  dark: {
    primary: "#3fae3a",
    link: "#5cc755",
    onPrimary: "#052e16",
    buttonHover: "#4cbb46",
    buttonActive: "#3aa535",
    primaryBg: "#14281a",
    primaryBgHover: "#1a3421",
  },
} as const satisfies Record<
  ResolvedThemeMode,
  {
    primary: string;
    link: string;
    onPrimary: string | null;
    buttonHover: string | null;
    buttonActive: string | null;
    primaryBg: string;
    primaryBgHover: string;
  }
>;

/** The width of the focus ring, antd's `controlOutlineWidth`. */
const FOCUS_RING_WIDTH = 2;

/**
 * One clearly visible focus ring in the brand colour for every field: text,
 * search, number, date and select inputs alike (Palmr v3 drew the same ring
 * on all of them). antd's default is a faint tint that is hard to see.
 */
export function focusRing(primary: string): NonNullable<ThemeConfig["components"]> {
  const shadow = `0 0 0 ${String(FOCUS_RING_WIDTH)}px ${primary}`;
  const field = { activeBorderColor: primary, activeShadow: shadow };
  return {
    Input: field,
    InputNumber: field,
    DatePicker: field,
    Mentions: field,
    Select: { activeBorderColor: primary, activeOutlineColor: primary },
  };
}

export function composeTheme(
  mode: ResolvedThemeMode,
  { accent, primaryColor }: Pick<Appearance, "accent" | "primaryColor">,
): ThemeConfig {
  const brand = ACCENT_PRESETS[accent] ?? safePrimaryColor(primaryColor);
  const algorithm = mode === "dark" ? theme.darkAlgorithm : theme.defaultAlgorithm;
  if (brand.toLowerCase() !== PALMYRA_PRIMARY_COLOR) {
    return {
      algorithm,
      token: {
        ...PALMYRA_TOKENS[mode],
        colorPrimary: brand,
        controlOutlineWidth: FOCUS_RING_WIDTH,
      },
      components: focusRing(brand),
    };
  }
  const green = PALMYRA_GREEN[mode];
  return {
    algorithm,
    token: {
      ...PALMYRA_TOKENS[mode],
      colorPrimary: green.primary,
      colorLink: green.link,
      // The design package's selection tint; the generated one is greyer.
      colorPrimaryBg: green.primaryBg,
      colorPrimaryBgHover: green.primaryBgHover,
      controlOutlineWidth: FOCUS_RING_WIDTH,
    },
    components: {
      ...focusRing(green.primary),
      ...(green.onPrimary === null
        ? {}
        : {
            Button: {
              primaryColor: green.onPrimary,
              colorPrimary: green.primary,
              colorPrimaryHover: green.buttonHover,
              colorPrimaryActive: green.buttonActive,
            },
          }),
    },
  };
}
