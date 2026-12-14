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
 * The frame of every page a visitor opens without an account (the home page,
 * share and receive links): one header, the page, one footer. A page may put
 * a photo behind it all (usePublicPhoto); the frame then dims it and switches
 * to the dark glass look, so the bars and cards read on any picture.
 */
export function PublicLayout({ children }: { children?: ReactNode }) {
  const { token } = theme.useToken();
  const [photo, setPhoto] = useState<string | null>(null);
  const frame = useMemo(() => ({ photo, setPhoto }), [photo]);
  return (
    <PublicFrameContext.Provider value={frame}>
      <div
        data-testid="public-backdrop"
        data-photo={photo === null ? "none" : "shown"}
        style={{
          minHeight: "100dvh",
          ...(photo === null
            ? { background: token.colorBgLayout }
            : {
                // A dark veil over the picture keeps light text readable on any photo.
                backgroundColor: "#0b0f0d",
                backgroundImage: `linear-gradient(180deg, rgba(0, 0, 0, 0.42) 0%, rgba(0, 0, 0, 0.28) 45%, rgba(0, 0, 0, 0.62) 100%), url("${photo}")`,
                backgroundSize: "cover",
                backgroundPosition: "center",
              }),
        }}
      >
        <ConfigProvider theme={photo === null ? {} : { algorithm: theme.darkAlgorithm }}>
          <Layout
            data-testid="public-layout"
            style={{ minHeight: "100dvh", background: "transparent" }}
          >
            <PublicHeader />
            <PublicMain>{children ?? <Outlet />}</PublicMain>
            <PublicFooter />
          </Layout>
        </ConfigProvider>
      </div>
    </PublicFrameContext.Provider>
  );
}
