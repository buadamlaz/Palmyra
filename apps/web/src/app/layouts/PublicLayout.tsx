import { IconLayoutDashboard, IconLogin2 } from "@tabler/icons-react";
import { Button, ConfigProvider, Flex, Layout, theme } from "antd";
import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, Outlet, useNavigate } from "react-router";
import { glassSurface, PublicFrameContext, useOnPublicPhoto } from "../../shared/ui/publicFrame";
import { useBootState } from "../bootstrap/bootState";
import { PATHS } from "../router/paths";
import { AppBrand } from "./AppBrand";
import { LanguageSwitcher, ThemeToggle } from "./HeaderControls";
import { PublicFooter } from "./PublicFooter";

const ICON = { "aria-hidden": true, focusable: "false", width: 18, height: 18 } as const;

/**
 * The one header of the public pages: the brand on the start side; language,
 * theme and the way in (sign in, or the dashboard when signed in) on the end.
 */
function PublicHeader() {
  const { bootstrap, me } = useBootState();
  const { token } = theme.useToken();
  const { t } = useTranslation(["common", "public"]);
  const navigate = useNavigate();
  const onPhoto = useOnPublicPhoto();
  return (
    <header
      data-testid="public-header"
      style={{
        position: "sticky",
        top: 0,
        zIndex: 10,
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        gap: token.marginSM,
        height: 64,
        paddingInline: `clamp(${String(token.padding)}px, 4vw, ${String(token.paddingXL)}px)`,
        ...(onPhoto
          ? { ...glassSurface(token, 55), borderInline: 0, borderTop: 0 }
          : {
              background: token.colorBgContainer,
              borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
            }),
      }}
    >
      <Link
        to={PATHS.root}
        aria-label={t("public:unavailable.home")}
        style={{ display: "flex", minWidth: 0, color: "inherit" }}
      >
        <AppBrand appName={bootstrap.appName} logoUrl={bootstrap.logoUrl} logoSize={28} />
      </Link>
      <Flex align="center" gap={token.marginXXS} style={{ flex: "none" }}>
        <LanguageSwitcher />
        <ThemeToggle />
        {me === null ? (
          <Button
            type="primary"
            icon={<IconLogin2 {...ICON} />}
            style={{ marginInlineStart: token.marginXS }}
            onClick={() => {
              void navigate(PATHS.login);
            }}
          >
            {t("common:publicHeader.signIn")}
          </Button>
        ) : (
          <Button
            icon={<IconLayoutDashboard {...ICON} />}
            style={{ marginInlineStart: token.marginXS }}
            onClick={() => {
              void navigate(PATHS.overview);
            }}
          >
            {t("common:publicHeader.dashboard")}
          </Button>
        )}
      </Flex>
    </header>
  );
}

function PublicMain({ children }: { children: ReactNode }) {
  const { token } = theme.useToken();
  const onPhoto = useOnPublicPhoto();
  return (
    <main
      style={{
        flex: 1,
        display: "flex",
        // Over a photo the card stands on the start side, the picture beside it.
        justifyContent: onPhoto ? "flex-start" : "center",
        alignItems: onPhoto ? "center" : "flex-start",
        paddingBlock: `clamp(${String(token.paddingLG)}px, 6vh, ${String(token.paddingXL * 2)}px)`,
        paddingInline: onPhoto
          ? `clamp(${String(token.padding)}px, 6vw, ${String(token.paddingXL * 3)}px)`
          : `clamp(${String(token.padding)}px, 4vw, ${String(token.paddingLG)}px)`,
      }}
    >
      {children}
    </main>
  );
}

/**
 * Over a photo the bars use light text, so they read on any picture. The app theme sets its text colours itself, so the dark algorithm
 * alone would keep them dark: they are set here too.
 */
const ON_PHOTO_THEME = {
  algorithm: theme.darkAlgorithm,
  token: {
    colorText: "rgba(255, 255, 255, 0.92)",
    colorTextSecondary: "rgba(255, 255, 255, 0.78)",
    colorTextTertiary: "rgba(255, 255, 255, 0.66)",
    colorTextDescription: "rgba(255, 255, 255, 0.66)",
  },
};

function OnPhotoTheme({ children }: { children: ReactNode }) {
  const onPhoto = useOnPublicPhoto();
  return onPhoto ? <ConfigProvider theme={ON_PHOTO_THEME}>{children}</ConfigProvider> : children;
}

/**
 * The frame of every page a visitor opens without an account (the home page,
 * share and receive links): one header, the page, one footer. A page may put
 * a photo behind it all (usePublicPhoto); the frame then dims it and turns its
 * bars dark, while the page's own cards keep the app's usual look.
 */
export function PublicLayout({ children }: { children?: ReactNode }) {
  const { token } = theme.useToken();
  const [photo, setPhoto] = useState<string | null>(null);
  const frame = useMemo(() => ({ photo, setPhoto }), [photo]);
  // A dark veil over the picture keeps the bars readable on any photo.
  const veil =
    "linear-gradient(180deg, rgba(0, 0, 0, 0.42) 0%, rgba(0, 0, 0, 0.2) 45%, rgba(0, 0, 0, 0.55) 100%)";
  return (
    <PublicFrameContext.Provider value={frame}>
      <div
        data-testid="public-backdrop"
        data-photo={photo === null ? "none" : photo === "" ? "pending" : "shown"}
        style={{
          minHeight: "100dvh",
          ...(photo === null
            ? { background: token.colorBgLayout }
            : {
                backgroundColor: "#0b0f0d",
                backgroundImage: photo === "" ? veil : `${veil}, url("${photo}")`,
                backgroundSize: "cover",
                backgroundPosition: "center",
              }),
        }}
      >
        <Layout
          data-testid="public-layout"
          style={{ minHeight: "100dvh", background: "transparent" }}
        >
          <OnPhotoTheme>
            <PublicHeader />
          </OnPhotoTheme>
          <PublicMain>{children ?? <Outlet />}</PublicMain>
          <OnPhotoTheme>
            <PublicFooter />
          </OnPhotoTheme>
        </Layout>
      </div>
    </PublicFrameContext.Provider>
  );
}
