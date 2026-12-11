import { Flex, Layout, theme } from "antd";
import { Link, Outlet } from "react-router";
import { useTranslation } from "react-i18next";
import { useBootState } from "../bootstrap/bootState";
import { PATHS } from "../router/paths";
import { AppBrand } from "./AppBrand";
import { LanguageSwitcher, ThemeToggle } from "./HeaderControls";
import { ShellFooter } from "./ShellFooter";

/**
 * The frame of pages a visitor opens without an account (a share link): the
 * brand, the content centred below it and the footer, as in the design package.
 */
export function PublicLayout() {
  const { bootstrap, me } = useBootState();
  const { token } = theme.useToken();
  const { t } = useTranslation("public");
  return (
    <Layout
      data-testid="public-layout"
      style={{ minHeight: "100dvh", background: token.colorBgLayout }}
    >
      <header
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          height: 64,
          paddingInline: `clamp(${String(token.padding)}px, 4vw, ${String(token.paddingXL)}px)`,
          background: token.colorBgContainer,
          borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        }}
      >
        <Link
          to={PATHS.root}
          aria-label={t("public:unavailable.home")}
          style={{ display: "flex", minWidth: 0, color: "inherit" }}
        >
          <AppBrand appName={bootstrap.appName} logoUrl={bootstrap.logoUrl} logoSize={28} />
        </Link>
        {/* Language and theme are saved to the account, so only a signed-in visitor gets them. */}
        {me ? (
          <Flex gap={token.marginXXS}>
            <LanguageSwitcher />
            <ThemeToggle />
          </Flex>
        ) : null}
      </header>
      <main
        style={{
          flex: 1,
          display: "flex",
          justifyContent: "center",
          alignItems: "flex-start",
          paddingBlock: `clamp(${String(token.paddingLG)}px, 6vh, ${String(token.paddingXL * 2)}px)`,
          paddingInline: `clamp(${String(token.padding)}px, 4vw, ${String(token.paddingLG)}px)`,
        }}
      >
        <Outlet />
      </main>
      <ShellFooter style={{ textAlign: "center" }} />
    </Layout>
  );
}
