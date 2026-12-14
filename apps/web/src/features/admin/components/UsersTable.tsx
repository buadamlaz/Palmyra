import {
  Avatar,
  Button,
  Dropdown,
  Empty,
  Flex,
  Grid,
  type MenuProps,
  Table,
  theme,
  Typography,
} from "antd";
import type { ColumnsType } from "antd/es/table";
import {
  IconBan,
  IconCheck,
  IconDots,
  IconEdit,
  IconKey,
  IconLockOpen,
  IconShield,
  IconShieldCheck,
  IconUser,
} from "@tabler/icons-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "react-router";
import { TableFrame, TableHeaderCell } from "../../../shared/ui/TableFrame";
import {
  useActivateUser,
  useChangeRole,
  useDeactivateUser,
  useResetUserPassword,
  useUnlockUser,
} from "../api/mutations";
import type { UserRole, UserRow } from "../types";
import { reportable } from "./feedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { OneTimeSecretModal } from "./OneTimeSecretModal";
import { isOverQuota, StorageUsage } from "./StorageUsage";
import { ActiveTag, RoleTag, SecurityTags } from "./UserTags";
import { UserText } from "../../../shared/ui/UserText";
import { ActionsHeader } from "../../../shared/ui/ActionsHeader";
import { DateTimeText } from "../../../shared/ui/DateTimeText";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

export type UserNotice = "activated" | "deactivated" | "unlocked" | "roleChanged";

export function fullName(user: Pick<UserRow, "firstName" | "lastName">): string {
  return `${user.firstName} ${user.lastName}`.trim();
}

function initials(user: Pick<UserRow, "firstName" | "lastName" | "username">): string {
  const letters = `${user.firstName.trim().slice(0, 1)}${user.lastName.trim().slice(0, 1)}`;
  return (letters === "" ? user.username.slice(0, 1) : letters).toUpperCase();
}

export function userPath(userId: string): string {
  return `/admin/users/${userId}`;
}

type StartAction = (
  userId: string,
  options: { onSuccess: () => void; onError: (error: Error) => void },
) => void;

type Confirming = "deactivate" | "role" | "reset" | null;

interface RowActionsProps {
  user: UserRow;
  onFailure: (error: unknown) => void;
  onNotice: (notice: UserNotice) => void;
}

/** The kebab menu of a row: open, role, password, lock and access, as in the design. */
function RowActions({ user, onFailure, onNotice }: RowActionsProps) {
  const { t } = useTranslation("admin");
  const navigate = useNavigate();
  const activate = useActivateUser();
  const deactivate = useDeactivateUser();
  const unlock = useUnlockUser();
  const changeRole = useChangeRole();
  const [temporaryPassword, setTemporaryPassword] = useState<string | null>(null);
  const reset = useResetUserPassword(setTemporaryPassword);
  const [confirming, setConfirming] = useState<Confirming>(null);
  const name = fullName(user) === "" ? user.username : fullName(user);
  const nextRole: UserRole = user.role === "admin" ? "user" : "admin";
  const close = () => {
    setConfirming(null);
  };

  const run = (start: StartAction, notice: UserNotice) => {
    start(user.id, {
      onSuccess: () => {
        onNotice(notice);
        close();
      },
      onError: (error) => {
        onFailure(reportable(error));
        close();
      },
    });
  };

  const items: MenuProps["items"] = [
    { key: "view", icon: <IconEdit {...ICON} />, label: t("users.actions.view") },
    {
      key: "role",
      icon: nextRole === "admin" ? <IconShieldCheck {...ICON} /> : <IconUser {...ICON} />,
      label: t(nextRole === "admin" ? "users.actions.makeAdmin" : "users.actions.makeUser"),
    },
    ...(user.hasLocalPassword
      ? [{ key: "reset", icon: <IconKey {...ICON} />, label: t("detail.account.resetPassword") }]
      : []),
    ...(user.isLockedOut
      ? [{ key: "unlock", icon: <IconLockOpen {...ICON} />, label: t("users.actions.unlock") }]
      : []),
    { type: "divider" as const },
    user.isActive
      ? {
          key: "deactivate",
          icon: <IconBan {...ICON} />,
          label: t("users.actions.deactivate"),
          danger: true,
        }
      : { key: "activate", icon: <IconCheck {...ICON} />, label: t("users.actions.activate") },
  ];

  return (
    <>
      <Dropdown
        trigger={["click"]}
        menu={{
          items,
          onClick: ({ key }) => {
            if (key === "view") {
              void navigate(userPath(user.id));
            } else if (key === "deactivate" || key === "role" || key === "reset") {
              setConfirming(key);
            } else if (key === "activate") {
              run(activate.mutate, "activated");
            } else if (key === "unlock") {
              run(unlock.mutate, "unlocked");
            }
          },
        }}
      >
        <Button
          type="text"
          size="small"
          icon={<IconDots {...ICON} />}
          aria-label={t("users.actions.label", { name })}
          loading={activate.isPending || unlock.isPending}
        />
      </Dropdown>
      <ConfirmDialog
        open={confirming === "deactivate"}
        title={t("users.deactivate.title", { name })}
        icon={IconBan}
        description={<Typography.Text>{t("users.deactivate.description")}</Typography.Text>}
        confirmLabel={t("users.deactivate.confirm")}
        danger
        loading={deactivate.isPending}
        onCancel={close}
        onConfirm={() => {
          run(deactivate.mutate, "deactivated");
        }}
      />
      <ConfirmDialog
        open={confirming === "role"}
        title={t("detail.account.roleDialog.title", { name })}
        icon={IconShield}
        description={
          <Typography.Text>
            {t("detail.account.roleDialog.description", { role: t(`roles.${nextRole}`) })}
          </Typography.Text>
        }
        confirmLabel={t("detail.account.roleDialog.confirm")}
        loading={changeRole.isPending}
        onCancel={close}
        onConfirm={() => {
          changeRole.mutate(
            { userId: user.id, role: nextRole },
            {
              onSuccess: () => {
                onNotice("roleChanged");
                close();
              },
              onError: (error) => {
                onFailure(reportable(error));
                close();
              },
            },
          );
        }}
      />
      <ConfirmDialog
        open={confirming === "reset"}
        title={t("detail.account.resetDialog.title", { name })}
        icon={IconKey}
        description={
          <Typography.Text>{t("detail.account.resetDialog.description")}</Typography.Text>
        }
        confirmLabel={t("detail.account.resetDialog.confirm")}
        danger
        loading={reset.isPending}
        onCancel={close}
        onConfirm={() => {
          reset.mutate(user.id, {
            onSuccess: close,
            onError: (error) => {
              onFailure(reportable(error));
              close();
            },
          });
        }}
      />
      <OneTimeSecretModal
        secret={temporaryPassword}
        title={t("detail.account.resetResult.title")}
        icon={IconKey}
        description={t("detail.account.resetResult.description", { name })}
        fieldLabel={t("detail.account.resetResult.label")}
        testId="temporary-password-result"
        onClose={() => {
          setTemporaryPassword(null);
        }}
      />
    </>
  );
}

interface UsersTableProps {
  users: readonly UserRow[];
  loading: boolean;
  filtered: boolean;
  onClearFilters: () => void;
  onFailure: (error: unknown) => void;
  onNotice: (notice: UserNotice) => void;
}

/**
 * The users list of the design: who (avatar, name, username), email, status,
 * role, last sign-in and usage, with the row menu at the end. On a phone only
 * the user, the status and the menu stay; the email, the sign-in and the
 * usage join as the window widens.
 */
export function UsersTable({
  users,
  loading,
  filtered,
  onClearFilters,
  onFailure,
  onNotice,
}: UsersTableProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const small = { fontSize: token.fontSizeSM } as const;
  // Below the tablet width the name gives way first and only the status badge stays.
  const screens = Grid.useBreakpoint();
  const narrow = screens.md !== true;
  // Wide enough for the columns of each step; a tighter window scrolls the table.
  const scrollWidth = screens.xl === true ? 1080 : screens.lg === true ? 860 : undefined;

  const columns: ColumnsType<UserRow> = [
    {
      key: "user",
      title: t("users.columns.user"),
      render: (_value, user) => (
        <Flex align="center" gap={token.marginSM} style={{ minWidth: 0 }}>
          <Avatar
            aria-hidden="true"
            size={32}
            style={{
              flex: "none",
              background: token.colorPrimaryBg,
              color: token.colorPrimaryText,
              border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorPrimaryBorder}`,
              fontSize: token.fontSizeSM,
              fontWeight: 600,
            }}
          >
            {initials(user)}
          </Avatar>
          <Flex vertical style={{ minWidth: 0, maxWidth: narrow ? 150 : 220 }}>
            <Link
              to={userPath(user.id)}
              data-testid="user-link"
              style={{
                display: "block",
                color: token.colorText,
                fontWeight: 500,
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
            >
              <UserText>{fullName(user) === "" ? user.username : fullName(user)}</UserText>
            </Link>
            <Typography.Text type="secondary" ellipsis style={{ fontSize: token.fontSizeSM }}>
              {t("users.usernameLine", { username: user.username })}
            </Typography.Text>
          </Flex>
        </Flex>
      ),
    },
    {
      key: "email",
      title: t("users.columns.email"),
      responsive: ["lg"],
      render: (_value, user) => (
        <Flex vertical style={{ minWidth: 0, maxWidth: 220 }}>
          <Typography.Text type="secondary" ellipsis={{ tooltip: user.email }}>
            <UserText>{user.email}</UserText>
          </Typography.Text>
          {user.pendingEmail === null ? null : (
            <Typography.Text type="warning" style={small} data-testid="pending-email">
              {t("users.pendingEmail", { email: user.pendingEmail })}
            </Typography.Text>
          )}
        </Flex>
      ),
    },
    {
      key: "status",
      title: t("users.columns.status"),
      render: (_value, user) => (
        <Flex gap={4} wrap style={{ maxWidth: 220 }}>
          <ActiveTag active={user.isActive} />
          {narrow ? null : <SecurityTags user={user} />}
        </Flex>
      ),
    },
    {
      key: "role",
      title: t("users.columns.role"),
      responsive: ["sm"],
      render: (_value, user) => <RoleTag role={user.role} />,
    },
    {
      key: "lastLogin",
      title: t("users.columns.lastSignIn"),
      responsive: ["xl"],
      render: (_value, user) =>
        user.lastLoginAt === null ? (
          <Typography.Text type="secondary" style={{ whiteSpace: "nowrap" }}>
            {t("users.neverSignedIn")}
          </Typography.Text>
        ) : (
          <DateTimeText value={user.lastLoginAt} secondary />
        ),
    },
    {
      key: "storage",
      title: t("users.columns.storage"),
      responsive: ["xl"],
      render: (_value, user) => (
        <StorageUsage
          usedBytes={user.usedBytes}
          effectiveQuotaBytes={user.effectiveQuotaBytes}
          overQuota={isOverQuota(user.usedBytes, user.effectiveQuotaBytes)}
          width={140}
          compact
        />
      ),
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("users.columns.actions")} />,
      align: "end",
      width: 56,
      // The menu stays in reach when a tighter window scrolls the table.
      ...(scrollWidth === undefined ? {} : { fixed: "end" as const }),
      render: (_value, user) => (
        <RowActions user={user} onFailure={onFailure} onNotice={onNotice} />
      ),
    },
  ];

  return (
    <TableFrame testId="users-table-frame">
      <Table<UserRow>
        rowKey="id"
        size="middle"
        columns={columns}
        components={{ header: { cell: TableHeaderCell } }}
        dataSource={[...users]}
        loading={loading}
        pagination={false}
        tableLayout="auto"
        {...(scrollWidth === undefined ? {} : { scroll: { x: scrollWidth } })}
        aria-label={t("users.tableLabel")}
        locale={{
          emptyText: (
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={t(filtered ? "users.empty.filtered" : "users.empty.none")}
            >
              {filtered ? <Button onClick={onClearFilters}>{t("users.empty.clear")}</Button> : null}
            </Empty>
          ),
        }}
      />
    </TableFrame>
  );
}
