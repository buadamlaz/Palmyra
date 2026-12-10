import { Flex, Grid, Layout, theme } from "antd";
import { Link, Outlet } from "react-router";
import { ErrorAlert } from "../../shared/errors";
import { useBootState } from "../bootstrap/bootState";
import { PATHS } from "../router/paths";
import { useSignOut } from "../session/useSignOut";
import { AppBrand } from "./AppBrand";
import { LanguageSwitcher, ThemeToggle } from "./HeaderControls";
import { ShellFooter } from "./ShellFooter";
import { UserMenu } from "./UserMenu";

const HEADER_HEIGHT = 64;
const CONTENT_MAX_WIDTH = 1280;
// Palmr v3 shows the instance name in bold at 24 px.
const BRAND_NAME_SIZE = 24;
const BRAND_NAME_SIZE_COMPACT = 20;

/**
 * The signed-in frame, laid out like the Palmr v3 interface: a sticky top bar
 * (brand on the start side; language, theme and the account menu on the end
 * side) over a centred content column. There is no side navigation.
 */
export function AppShell() {
  const { bootstrap, me } = useBootState();
  const { token } = theme.useToken();
  const { signOut, isPending, error } = useSignOut();
  const screens = Grid.useBreakpoint();
  const desktop = screens.lg === true;
  const gutter = desktop ? token.paddingLG : token.padding;
  const column = { width: "100%", maxWidth: CONTENT_MAX_WIDTH, marginInline: "auto" } as const;

  return (
    <Layout
      style={{ minHeight: "100dvh", background: token.colorBgLayout }}
      data-testid="app-shell"
    >
      <Layout.Header
        data-testid="app-header"
        style={{
          position: "sticky",
          top: 0,
          zIndex: token.zIndexBase + 10,
          height: HEADER_HEIGHT,
          padding: 0,
          lineHeight: token.lineHeight,
          background: `color-mix(in srgb, ${token.colorBgLayout} 70%, transparent)`,
          backdropFilter: "blur(8px)",
          WebkitBackdropFilter: "blur(8px)",
          borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        }}
      >
        <Flex
          align="center"
          justify="space-between"
          gap={token.marginSM}
          style={{ ...column, height: "100%", paddingInline: gutter }}
        >
          <Link
            to={PATHS.overview}
            data-testid="app-home"
            style={{ display: "flex", minWidth: 0, color: "inherit" }}
          >
            <AppBrand
              appName={bootstrap.appName}
              logoUrl={bootstrap.logoUrl}
              logoSize={32}
              nameFontSize={desktop ? BRAND_NAME_SIZE : BRAND_NAME_SIZE_COMPACT}
            />
          </Link>
          <Flex align="center" gap={token.marginXXS} style={{ flex: "none" }}>
            <LanguageSwitcher />
            <ThemeToggle />
            {me === null ? null : (
              <UserMenu
                user={me.user}
                isAdmin={me.user.role === "admin"}
                signingOut={isPending}
                onSignOut={() => {
                  void signOut();
                }}
              />
            )}
          </Flex>
        </Flex>
      </Layout.Header>
      {error === null ? null : (
        <div style={{ ...column, paddingInline: gutter, paddingTop: token.padding }}>
          <ErrorAlert error={error} />
        </div>
      )}
      <Layout.Content
        data-testid="app-main"
        style={{
          ...column,
          paddingInline: gutter,
          paddingTop: desktop ? token.paddingXL : token.paddingLG,
          paddingBottom: token.paddingXL,
        }}
      >
        <Outlet />
      </Layout.Content>
      <ShellFooter style={{ paddingInline: gutter }} />
      {/* Transfer Center dock: the future Transfer Center mounts here and is empty until then. */}
      <div data-transfer-dock="" />
    </Layout>
  );
}
