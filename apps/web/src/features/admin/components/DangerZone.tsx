import { IconBan, IconCheck, IconLogout, IconTrash } from "@tabler/icons-react";
import { Button, Flex, theme, Typography } from "antd";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import {
  useActivateUser,
  useDeactivateUser,
  useDeleteUser,
  useRevokeUserSessions,
} from "../api/mutations";
import { useUserDeletionImpact } from "../api/queries";
import type { UserDetail } from "../types";
import { FeedbackAlerts, useActionFeedback } from "./ActionFeedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { Section } from "./Section";
import { UserDeletionSummary } from "./UserDeletionSummary";
import { deletedUserState } from "./deletedUser";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

type DangerNotice = "deactivated" | "activated" | "sessionsRevoked";
type Confirming = "deactivate" | "revoke" | "delete" | "deleteFinal" | null;

interface ActionRowProps {
  title: string;
  description: string;
  children: React.ReactNode;
}

function ActionRow({ title, description, children }: ActionRowProps) {
  const { token } = theme.useToken();
  return (
    <Flex justify="space-between" align="center" gap={token.margin} wrap>
      <Flex vertical gap={2} style={{ flex: "1 1 280px", minWidth: 0 }}>
        <Typography.Text strong>{title}</Typography.Text>
        <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
          {description}
        </Typography.Text>
      </Flex>
      {/* Stays at the end of the row when it wraps to its own line. */}
      <div style={{ marginInlineStart: "auto" }}>{children}</div>
    </Flex>
  );
}

export function DangerZone({ user }: { user: UserDetail }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const feedback = useActionFeedback<DangerNotice>();
  const activate = useActivateUser();
  const deactivate = useDeactivateUser();
  const revoke = useRevokeUserSessions();
  const remove = useDeleteUser();
  const impact = useUserDeletionImpact(user.id);
  const navigate = useNavigate();
  const [confirming, setConfirming] = useState<Confirming>(null);
  const fullName = `${user.firstName} ${user.lastName}`.trim();
  const name = fullName === "" ? user.username : fullName;
  const blocker = impact.data?.blocker ?? null;

  return (
    <Section
      title={t("detail.danger.title")}
      description={t("detail.danger.description")}
      testId="user-danger"
      tone="danger"
    >
      <Flex vertical gap={token.margin}>
        <FeedbackAlerts
          feedback={feedback}
          noticeKey={(notice) => `detail.danger.notice.${notice}`}
        />
        {user.isActive ? (
          <ActionRow
            title={t("detail.danger.deactivate.title")}
            description={t("detail.danger.deactivate.description")}
          >
            <Button
              icon={<IconBan {...ICON} />}
              danger
              loading={deactivate.isPending}
              onClick={() => {
                feedback.clear();
                setConfirming("deactivate");
              }}
            >
              {t("detail.danger.deactivate.action")}
            </Button>
          </ActionRow>
        ) : (
          <ActionRow
            title={t("detail.danger.activate.title")}
            description={t("detail.danger.activate.description")}
          >
            <Button
              icon={<IconCheck {...ICON} />}
              type="primary"
              loading={activate.isPending}
              onClick={() => {
                feedback.clear();
                activate.mutate(user.id, {
                  onSuccess: () => {
                    feedback.succeed("activated");
                  },
                  onError: feedback.fail,
                });
              }}
            >
              {t("detail.danger.activate.action")}
            </Button>
          </ActionRow>
        )}
        <ActionRow
          title={t("detail.danger.revoke.title")}
          description={t("detail.danger.revoke.description")}
        >
          <Button
            icon={<IconLogout {...ICON} />}
            danger
            loading={revoke.isPending}
            onClick={() => {
              feedback.clear();
              setConfirming("revoke");
            }}
          >
            {t("detail.danger.revoke.action")}
          </Button>
        </ActionRow>
        <ActionRow
          title={t("detail.danger.delete.title")}
          description={t(`detail.danger.delete.${blocker ?? "description"}`)}
        >
          <Button
            icon={<IconTrash {...ICON} />}
            danger
            disabled={blocker !== null}
            loading={remove.isPending}
            onClick={() => {
              feedback.clear();
              setConfirming("delete");
            }}
          >
            {t("detail.danger.delete.action")}
          </Button>
        </ActionRow>
      </Flex>
      <ConfirmDialog
        open={confirming === "deactivate"}
        title={t("detail.danger.deactivate.dialogTitle", { name })}
        icon={IconBan}
        description={
          <Typography.Text>{t("detail.danger.deactivate.dialogDescription")}</Typography.Text>
        }
        confirmLabel={t("detail.danger.deactivate.confirm")}
        danger
        loading={deactivate.isPending}
        onCancel={() => {
          setConfirming(null);
        }}
        onConfirm={() => {
          deactivate.mutate(user.id, {
            onSuccess: () => {
              setConfirming(null);
              feedback.succeed("deactivated");
            },
            onError: (error) => {
              setConfirming(null);
              feedback.fail(error);
            },
          });
        }}
      />
      <ConfirmDialog
        open={confirming === "revoke"}
        title={t("detail.danger.revoke.dialogTitle", { name })}
        icon={IconLogout}
        description={
          <Typography.Text>{t("detail.danger.revoke.dialogDescription")}</Typography.Text>
        }
        confirmLabel={t("detail.danger.revoke.confirm")}
        danger
        loading={revoke.isPending}
        onCancel={() => {
          setConfirming(null);
        }}
        onConfirm={() => {
          revoke.mutate(user.id, {
            onSuccess: () => {
              setConfirming(null);
              feedback.succeed("sessionsRevoked");
            },
            onError: (error) => {
              setConfirming(null);
              feedback.fail(error);
            },
          });
        }}
      />
      <ConfirmDialog
        open={confirming === "delete"}
        title={t("detail.danger.delete.dialogTitle", { name })}
        icon={IconTrash}
        description={
          <Typography.Text>{t("detail.danger.delete.dialogDescription")}</Typography.Text>
        }
        confirmLabel={t("detail.danger.delete.continue")}
        danger
        onCancel={() => {
          setConfirming(null);
        }}
        onConfirm={() => {
          // The figures of the last step are the ones at this moment.
          void impact.refetch();
          setConfirming("deleteFinal");
        }}
      />
      <ConfirmDialog
        open={confirming === "deleteFinal"}
        title={t("detail.danger.delete.dialogTitle", { name })}
        icon={IconTrash}
        description={
          <UserDeletionSummary
            impact={impact.isFetching ? undefined : impact.data}
            error={impact.isFetching ? null : impact.error}
          />
        }
        confirmLabel={t("detail.danger.delete.confirm")}
        danger
        disabled={impact.isFetching || impact.isError}
        loading={remove.isPending}
        onCancel={() => {
          setConfirming(null);
        }}
        onConfirm={() => {
          remove.mutate(user.id, {
            onSuccess: () => {
              void navigate("/admin/users", { state: deletedUserState(name) });
            },
            onError: (error) => {
              setConfirming(null);
              feedback.fail(error);
            },
          });
        }}
      />
    </Section>
  );
}
