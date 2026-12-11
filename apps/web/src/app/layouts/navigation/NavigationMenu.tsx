import { ConfigProvider, Menu, theme, type MenuProps } from "antd";
import { useTranslation } from "react-i18next";
import { NavLink } from "react-router";
import type { NavigationEntry } from "./registry";

export interface NavigationMenuProps {
  entries: readonly NavigationEntry[];
  selectedKey: string | null;
  collapsed?: boolean;
  onNavigate?: () => void;
}

/** The side menu of the design package: main pages, then a "Management" group for admins. */
export function NavigationMenu({
  entries,
  selectedKey,
  collapsed = false,
  onNavigate,
}: NavigationMenuProps) {
  const { t } = useTranslation(["common", "files", "shares", "reverseShares", "admin"]);
  const { token } = theme.useToken();
  const item = (entry: NavigationEntry) => ({
    key: entry.key,
    icon: <span className="anticon">{entry.icon}</span>,
    title: t(entry.labelKey),
    label: (
      <NavLink to={entry.path} onClick={onNavigate}>
        {t(entry.labelKey)}
      </NavLink>
    ),
  });
  const main = entries.filter((entry) => entry.section === "main").map(item);
  const admin = entries.filter((entry) => entry.section === "admin").map(item);
  const items: MenuProps["items"] = [
    ...main,
    ...(admin.length === 0
      ? []
      : collapsed
        ? [{ type: "divider" as const }, ...admin]
        : [
            { type: "group" as const, key: "admin", label: t("common:nav.admin"), children: admin },
          ]),
  ];
  return (
    <ConfigProvider
      theme={{
        components: {
          Menu: {
            itemBg: "transparent",
            itemHeight: 40,
            itemMarginInline: 0,
            itemMarginBlock: token.marginXXS,
            itemBorderRadius: token.borderRadiusLG,
            itemColor: token.colorTextSecondary,
            itemHoverColor: token.colorText,
            itemHoverBg: token.colorFillTertiary,
            itemSelectedBg: token.colorPrimaryBg,
            itemSelectedColor: token.colorPrimaryText,
            groupTitleColor: token.colorTextTertiary,
            groupTitleFontSize: token.fontSizeSM,
            iconSize: 18,
            collapsedIconSize: 18,
            collapsedWidth: 48,
            iconMarginInlineEnd: token.marginSM,
            activeBarBorderWidth: 0,
            fontSize: token.fontSize,
          },
        },
      }}
    >
      <Menu
        mode="inline"
        inlineCollapsed={collapsed}
        selectedKeys={selectedKey === null ? [] : [selectedKey]}
        items={items}
        style={{ borderInlineEnd: "none", background: "transparent", fontWeight: 500 }}
      />
    </ConfigProvider>
  );
}
