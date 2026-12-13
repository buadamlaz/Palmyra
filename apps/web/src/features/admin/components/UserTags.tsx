import { Tag } from "antd";
import { useTranslation } from "react-i18next";
import type { UserRow } from "../types";

const TAG_STYLE = { marginInlineEnd: 0 } as const;

/** The role badge: admins stand out in red, as in the design; users stay neutral. */
export function RoleTag({ role }: { role: string }) {
  const { t } = useTranslation("admin");
  return (
    <Tag
      color={role === "admin" ? "error" : "default"}
      variant="filled"
      style={TAG_STYLE}
      data-testid="role-tag"
    >
      {role === "admin" ? t("roles.admin") : t("roles.user")}
    </Tag>
  );
}

export function ActiveTag({ active }: { active: boolean }) {
  const { t } = useTranslation("admin");
  return (
    <Tag
      color={active ? "success" : "default"}
      variant="filled"
      style={TAG_STYLE}
      data-testid="active-tag"
    >
      {t(active ? "status.active" : "status.inactive")}
    </Tag>
  );
}

type SecurityState = Pick<
  UserRow,
  "isLockedOut" | "mustChangePassword" | "hasLocalPassword" | "twoFactorEnabled"
>;

/** The account states next to the status badge: lock, forced change, SSO only, 2FA. */
export function SecurityTags({ user }: { user: SecurityState }) {
  const { t } = useTranslation("admin");
  const tags: { key: string; label: string; color?: string }[] = [];
  if (user.isLockedOut) {
    tags.push({ key: "locked", label: t("tags.locked"), color: "warning" });
  }
  if (user.mustChangePassword) {
    tags.push({ key: "mustChange", label: t("tags.mustChangePassword"), color: "gold" });
  }
  if (!user.hasLocalPassword) {
    tags.push({ key: "sso", label: t("tags.ssoOnly") });
  }
  if (user.twoFactorEnabled) {
    tags.push({ key: "2fa", label: t("tags.twoFactor"), color: "success" });
  }
  return (
    <>
      {tags.map((tag) => (
        <Tag
          key={tag.key}
          variant="outlined"
          {...(tag.color === undefined ? {} : { color: tag.color })}
          style={TAG_STYLE}
        >
          {tag.label}
        </Tag>
      ))}
    </>
  );
}
