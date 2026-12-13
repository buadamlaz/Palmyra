import { IconLayoutSidebar, IconMenu2 } from "@tabler/icons-react";
import { Button, ConfigProvider, Drawer, Flex, Grid, Layout, theme } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, Outlet, useLocation } from "react-router";
import { ErrorAlert } from "../../shared/errors";
import { useBootState } from "../bootstrap/bootState";
import { PATHS } from "../router/paths";
import { useSignOut } from "../session/useSignOut";
import { AppBrand } from "./AppBrand";
import { LanguageSwitcher, ThemeToggle } from "./HeaderControls";
import { BottomTabs } from "./navigation/BottomTabs";
import { useTextDirection } from "./navigation/direction";
import { NavigationMenu } from "./navigation/NavigationMenu";
import {
  NAV_ENTRIES,
  type NavigationEntry,
  selectedNavigationKey,
  visibleNavigation,
} from "./navigation/registry";
import { ShellFooter } from "./ShellFooter";
import { UploadCenter } from "../../features/files";
import { SiderStorage } from "./SiderStorage";
import { UserMenu } from "./UserMenu";
import { readSiderCollapsed, writeSiderCollapsed } from "./siderPreference";

const SIDER_WIDTH = 240;
const COLLAPSED_SIDER_WIDTH = 72;
const HEADER_HEIGHT = 64;
const BOTTOM_TABS_CLEARANCE = 72;
const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

export interface AppShellProps {
  entries?: readonly NavigationEntry[];
}

/**
 * The signed-in frame of the design package: a side menu (logo, pages, the
 * management group for admins, storage), a top bar (language, light/dark
 * mode, account menu) and the page. Narrow screens get a drawer and tabs.
 */
export function AppShell({ entries = NAV_ENTRIES }: AppShellProps) {
  const { bootstrap, me } = useBootState();
  const { t } = useTranslation("common");
  const { token } = theme.useToken();
  const direction = useTextDirection();
  const { signOut, isPending, error } = useSignOut();
  const location = useLocation();
  const screens = Grid.useBreakpoint();
  const desktop = screens.lg === true;
  const phone = screens.md !== true;
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [collapsed, setCollapsed] = useState(readSiderCollapsed);

  const visible = visibleNavigation(entries, me?.user.role);
  const selectedKey = selectedNavigationKey(visible, location.pathname);
  const hairline = `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`;
  const gutter = desktop ? token.paddingXL : token.padding;

  const brand = (showName: boolean, size: number) => (
    <Link
      to={PATHS.overview}
      data-testid="app-home"
      aria-label={showName ? undefined : bootstrap.appName}
      style={{ display: "flex", minWidth: 0, color: "inherit" }}
      onClick={() => {
        setDrawerOpen(false);
      }}
    >
      <AppBrand
        appName={bootstrap.appName}
        logoUrl={bootstrap.logoUrl}
        logoSize={size}
        showName={showName}
        nameFontSize={22}
      />
    </Link>
  );

  const navigation = (onNavigate?: () => void) => (
    <nav aria-label={t("nav.label")}>
      <NavigationMenu
        entries={visible}
        selectedKey={selectedKey}
        collapsed={desktop && collapsed}
        {...(onNavigate ? { onNavigate } : {})}
      />
    </nav>
  );

  const collapseLabel = t(collapsed ? "nav.expand" : "nav.collapse");

  return (
    <Layout
      style={{ minHeight: "100dvh", background: token.colorBgLayout }}
      data-testid="app-shell"
    >
      {desktop ? (
        <Layout.Sider
          width={SIDER_WIDTH}
          collapsedWidth={COLLAPSED_SIDER_WIDTH}
          collapsed={collapsed}
          trigger={null}
          data-testid="app-sider"
          style={{
            position: "sticky",
            top: 0,
            height: "100dvh",
            background: token.colorBgContainer,
            borderInlineEnd: hairline,
          }}
        >
          <Flex vertical style={{ height: "100%", padding: token.paddingSM }}>
            <Flex
              align="center"
              justify={collapsed ? "center" : "flex-start"}
              style={{
                height: HEADER_HEIGHT - token.paddingSM,
                paddingInline: collapsed ? 0 : token.paddingXS,
              }}
            >
              {brand(!collapsed, 30)}
            </Flex>
            <div style={{ marginTop: token.marginXS, flex: 1, minHeight: 0, overflowY: "auto" }}>
              {navigation()}
            </div>
            {collapsed ? null : <SiderStorage isAdmin={me?.user.role === "admin"} />}
          </Flex>
        </Layout.Sider>
      ) : null}
      <Layout style={{ background: token.colorBgLayout, minWidth: 0 }}>
        <Layout.Header
          data-testid="app-header"
          style={{
            position: "sticky",
            top: 0,
            zIndex: token.zIndexBase + 10,
            height: HEADER_HEIGHT,
            paddingInline: gutter,
            background: token.colorBgContainer,
            borderBottom: hairline,
            lineHeight: token.lineHeight,
          }}
        >
          <Flex align="center" gap={token.marginXS} style={{ height: "100%" }}>
            {desktop ? (
              <Button
                type="text"
                aria-label={collapseLabel}
                aria-expanded={!collapsed}
                title={collapseLabel}
                icon={<IconLayoutSidebar {...ICON} />}
                onClick={() => {
                  const next = !collapsed;
                  writeSiderCollapsed(next);
                  setCollapsed(next);
                }}
                style={{
                  width: 40,
                  height: 40,
                  fontSize: 20,
                  color: token.colorTextSecondary,
                  marginInlineStart: -token.marginXS,
                }}
              />
            ) : (
              <>
                <Button
                  type="text"
                  aria-label={t("nav.open")}
                  aria-expanded={drawerOpen}
                  icon={<IconMenu2 {...ICON} />}
                  onClick={() => {
                    setDrawerOpen(true);
                  }}
                  style={{
                    width: 40,
                    height: 40,
                    fontSize: 20,
                    marginInlineStart: -token.marginXS,
                  }}
                />
                {brand(true, 28)}
              </>
            )}
            <Flex flex={1} justify="flex-end" align="center" gap={token.marginXXS}>
              <LanguageSwitcher />
              <ThemeToggle />
              {me === null ? null : (
                <UserMenu
                  user={me.user}
                  isAdmin={me.user.role === "admin"}
                  compact={phone}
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
          <div style={{ paddingInline: gutter, paddingTop: token.padding }}>
            <ErrorAlert error={error} />
          </div>
        )}
        <Layout.Content
          data-testid="app-main"
          style={{
            paddingInline: gutter,
            paddingTop: desktop ? token.paddingXL - 4 : token.paddingLG,
            width: "100%",
            paddingBottom: token.paddingXL,
          }}
        >
          <Outlet />
        </Layout.Content>
        <ShellFooter style={{ paddingInline: gutter }} />
        {phone ? <div aria-hidden="true" style={{ height: BOTTOM_TABS_CLEARANCE }} /> : null}
      </Layout>
      {desktop ? null : (
        <ConfigProvider theme={{ components: { Drawer: { paddingLG: token.paddingSM } } }}>
          <Drawer
            open={drawerOpen}
            onClose={() => {
              setDrawerOpen(false);
            }}
            placement={direction === "rtl" ? "right" : "left"}
            size={SIDER_WIDTH + token.paddingLG}
            title={brand(true, 28)}
          >
            <Flex vertical gap={token.margin} style={{ height: "100%" }}>
              <div style={{ flex: 1 }}>
                {navigation(() => {
                  setDrawerOpen(false);
                })}
              </div>
              <SiderStorage isAdmin={me?.user.role === "admin"} />
            </Flex>
          </Drawer>
        </ConfigProvider>
      )}
      {phone ? <BottomTabs entries={visible} selectedKey={selectedKey} /> : null}
      <UploadCenter />
      {/* Transfer Center dock: the future Transfer Center mounts here and is empty until then. */}
      <div data-transfer-dock="" />
    </Layout>
  );
}
