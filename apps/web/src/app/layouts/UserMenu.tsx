import { Avatar, Button, Dropdown, Flex, theme, Typography, type MenuProps } from "antd";
import { IconChevronDown, IconLogout, IconPalette, IconUser } from "@tabler/icons-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { resolveApiUrl } from "../../shared/api/basePath";
import type { Me } from "../bootstrap/queries";
import { PATHS } from "../router/paths";
import { UserText } from "../../shared/ui/UserText";

const SIGN_OUT = "sign-out";

export function userDisplayName(user: Me["user"]): string {
  const name = [user.firstName, user.lastName]
    .map((part) => part.trim())
    .filter((part) => part.length > 0)
    .join(" ");
  return name.length > 0 ? name : user.username;
}

export function userInitials(user: Me["user"]): string {
  const initials = `${user.firstName.trim().slice(0, 1)}${user.lastName.trim().slice(0, 1)}`
    .trim()
    .toUpperCase();
  return initials.length > 0 ? initials : userDisplayName(user).slice(0, 1).toUpperCase();
}

export interface UserMenuProps {
  user: Me["user"];
  isAdmin: boolean;
  /** Narrow screens show only the avatar. */
  compact?: boolean;
  onSignOut: () => void;
  signingOut: boolean;
}

function UserAvatar({ user, size }: { user: Me["user"]; size: number }) {
  const { token } = theme.useToken();
  return (
    <Avatar
      size={size}
      alt=""
      style={{
        flex: "none",
        fontSize: size * 0.4,
        fontWeight: 600,
        color: token.colorPrimaryText,
        background: token.colorPrimaryBg,
      }}
      {...(user.avatarUrl === null ? {} : { src: resolveApiUrl(user.avatarUrl) })}
    >
      {userInitials(user)}
    </Avatar>
  );
}

function icon(node: ReactNode) {
  return <span className="anticon">{node}</span>;
}

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

/**
 * The account menu of the design package: the avatar (with name and role on
 * wide screens) opens name and e-mail, the personal pages and sign out. The
 * administration pages live in the side menu. The role is presentation only;
 * it comes from `/auth/me` and the server checks every request.
 */
export function UserMenu({ user, isAdmin, compact = false, onSignOut, signingOut }: UserMenuProps) {
  const { t } = useTranslation(["common", "settings", "admin"]);
  const { token } = theme.useToken();
  const navigate = useNavigate();
  const name = userDisplayName(user);
  const items: MenuProps["items"] = [
    {
      key: PATHS.settingsProfile,
      label: t("settings:sections.profile"),
      icon: icon(<IconUser {...ICON} />),
    },
    {
      key: PATHS.settingsAppearance,
      label: t("settings:sections.appearance"),
      icon: icon(<IconPalette {...ICON} />),
    },
    { type: "divider" as const },
    {
      key: SIGN_OUT,
      label: t("common:user.menu.signOut"),
      icon: icon(<IconLogout {...ICON} />),
      danger: true,
      disabled: signingOut,
    },
  ];
  const onClick: MenuProps["onClick"] = ({ key }) => {
    if (key === SIGN_OUT) {
      onSignOut();
      return;
    }
    void navigate(key);
  };
  return (
    <Dropdown
      menu={{ items, onClick, style: { boxShadow: "none", background: "transparent" } }}
      trigger={["click"]}
      placement="bottomRight"
      popupRender={(menu) => (
        <div
          style={{
            minWidth: 240,
            background: token.colorBgElevated,
            borderRadius: token.borderRadiusLG,
            boxShadow: token.boxShadowSecondary,
            overflow: "hidden",
          }}
        >
          <Flex
            vertical
            data-testid="user-menu-card"
            style={{
              paddingInline: token.padding,
              paddingBlock: token.paddingSM,
              borderBottom: `${String(token.lineWidth)}px ${token.lineType} ${token.colorSplit}`,
              minWidth: 0,
            }}
          >
            <Typography.Text strong ellipsis>
              <UserText>{name}</UserText>
            </Typography.Text>
            <Typography.Text type="secondary" ellipsis style={{ fontSize: token.fontSizeSM }}>
              <UserText>{user.email}</UserText>
            </Typography.Text>
          </Flex>
          <div style={{ padding: token.paddingXXS }}>{menu}</div>
        </div>
      )}
    >
      {compact ? (
        <Button
          type="text"
          shape="circle"
          aria-label={t("common:user.menu.label")}
          loading={signingOut}
          style={{ width: 40, height: 40, padding: 0 }}
        >
          <UserAvatar user={user} size={36} />
        </Button>
      ) : (
        <Button
          type="text"
          aria-label={t("common:user.menu.label")}
          loading={signingOut}
          style={{ height: 44, paddingInline: token.paddingXXS, borderRadius: 24 }}
        >
          <Flex align="center" gap={token.marginSM}>
            <UserAvatar user={user} size={36} />
            <Flex vertical align="start" style={{ lineHeight: 1.25, minWidth: 0, maxWidth: 180 }}>
              <Typography.Text strong ellipsis style={{ fontSize: token.fontSizeSM }}>
                <UserText>{name}</UserText>
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM - 1 }}>
                {t(isAdmin ? "admin:roles.admin" : "admin:roles.user")}
              </Typography.Text>
            </Flex>
            <IconChevronDown {...ICON} style={{ color: token.colorTextTertiary }} />
          </Flex>
        </Button>
      )}
    </Dropdown>
  );
}
