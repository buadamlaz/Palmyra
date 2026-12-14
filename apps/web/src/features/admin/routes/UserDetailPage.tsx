import { Alert, Flex, Grid, Skeleton, Tag, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";
import { useParams } from "react-router";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { useUser } from "../api/queries";
import { AccountCard } from "../components/AccountCard";
import { DangerZone } from "../components/DangerZone";
import { EmailCard } from "../components/EmailCard";
import { IdentityCard } from "../components/IdentityCard";
import { SessionsCard } from "../components/SessionsCard";
import { StorageCard } from "../components/StorageCard";
import { ActiveTag, RoleTag } from "../components/UserTags";

/** Renders the app's page header for this user (the v3 header lives in the app shell). */
export type UserDetailHeader = (title: string) => ReactNode;

export function UserDetailPage({ header }: { header: UserDetailHeader }) {
  const { userId = "" } = useParams();
  return <UserDetail key={userId} userId={userId} header={header} />;
}

function UserDetail({ userId, header }: { userId: string; header: UserDetailHeader }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const screens = Grid.useBreakpoint();
  const wide = screens.xl === true;
  const user = useUser(userId);

  if (user.isPending) {
    return (
      <section data-testid="admin-user-page">
        {header(t("detail.loading"))}
        <Skeleton active paragraph={{ rows: 8 }} />
      </section>
    );
  }
  if (user.isError) {
    const missing = user.error instanceof ApiError && user.error.code === "USER_NOT_FOUND";
    return (
      <section data-testid="admin-user-page">
        {header(t(missing ? "detail.notFound" : "detail.failed"))}
        <ErrorAlert error={user.error} />
      </section>
    );
  }

  const detail = user.data;
  const name = `${detail.firstName} ${detail.lastName}`.trim();

  return (
    <section data-testid="admin-user-page" data-user-id={detail.id}>
      {header(name === "" ? detail.username : name)}
      <Flex
        justify="space-between"
        align="center"
        gap={token.marginSM}
        wrap
        style={{ marginTop: -token.marginSM, marginBottom: token.marginLG }}
      >
        <Typography.Text type="secondary">
          {t("detail.subtitle", { username: detail.username, email: detail.email })}
        </Typography.Text>
        <Flex gap={token.marginXS} align="center" wrap>
          <RoleTag role={detail.role} />
          <ActiveTag active={detail.isActive} />
          {detail.isLockedOut ? (
            <Tag color="warning" variant="filled" style={{ marginInlineEnd: 0 }}>
              {t("tags.locked")}
            </Tag>
          ) : null}
          {detail.overQuota ? (
            <Tag color="warning" variant="filled" style={{ marginInlineEnd: 0 }}>
              {t("storage.overQuota")}
            </Tag>
          ) : null}
        </Flex>
      </Flex>
      {detail.isActive ? null : (
        <Alert
          type="info"
          showIcon
          style={{ marginBottom: token.margin }}
          title={t("detail.inactiveNotice")}
        />
      )}
      <Flex gap={token.margin} align="flex-start" vertical={!wide} style={{ width: "100%" }}>
        <Flex vertical gap={token.margin} style={{ flex: 1, minWidth: 0, width: "100%" }}>
          <IdentityCard user={detail} />
          <EmailCard user={detail} />
          <AccountCard user={detail} />
        </Flex>
        <Flex vertical gap={token.margin} style={{ flex: 1, minWidth: 0, width: "100%" }}>
          <StorageCard user={detail} />
          {/* Actions first: a long session list must not push them out of reach. */}
          <DangerZone user={detail} />
          <SessionsCard userId={detail.id} />
        </Flex>
      </Flex>
    </section>
  );
}
