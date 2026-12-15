import {
  IconDatabaseExport,
  IconDeviceFloppy,
  IconDownload,
  IconRefresh,
  IconTrash,
} from "@tabler/icons-react";
import {
  Alert,
  Button,
  Flex,
  InputNumber,
  Select,
  Skeleton,
  Table,
  type TableColumnsType,
  Tag,
  theme,
  Tooltip,
  Typography,
} from "antd";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { ActionsHeader } from "../../../shared/ui/ActionsHeader";
import { DateTimeText } from "../../../shared/ui/DateTimeText";
import { FormActions } from "../../../shared/ui/FormActions";
import {
  type Backup,
  type BackupFrequency,
  type BackupSchedule,
  useBackups,
  useCreateBackup,
  useDeleteBackup,
  useDownloadBackup,
  useSaveBackupSchedule,
} from "../api/backups";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { Section } from "./Section";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;
const FREQUENCIES: readonly BackupFrequency[] = ["off", "daily", "weekly", "monthly"];
const MIN_KEEP = 1;
const MAX_KEEP = 100;

/**
 * Settings → Backup: the automatic schedule, "Back up now" and the backups
 * kept on the server, each downloadable as one ZIP of the database and the
 * instance key. Restoring is an operator step, explained here.
 */
export function BackupPanel() {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const backups = useBackups();
  if (backups.isPending) {
    return <Skeleton active paragraph={{ rows: 6 }} />;
  }
  if (backups.isError) {
    return (
      <Flex vertical gap={token.marginSM}>
        <ErrorAlert error={backups.error} />
        <FormActions>
          <Button
            icon={<IconRefresh {...ICON} />}
            onClick={() => {
              void backups.refetch();
            }}
          >
            {t("common.retry")}
          </Button>
        </FormActions>
      </Flex>
    );
  }
  return (
    <>
      <ScheduleForm
        key={`${backups.data.schedule.frequency}:${String(backups.data.schedule.keepCount)}`}
        schedule={backups.data.schedule}
      />
      <BackupList backups={backups.data.backups} directory={backups.data.directory} />
    </>
  );
}

function ScheduleForm({ schedule }: { schedule: BackupSchedule }) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const id = useId();
  const save = useSaveBackupSchedule();
  const feedback = useActionFeedback<"saved">();
  const [frequency, setFrequency] = useState<BackupFrequency>(schedule.frequency);
  const [keepCount, setKeepCount] = useState<number | null>(schedule.keepCount);
  const validKeep = keepCount !== null && keepCount >= MIN_KEEP && keepCount <= MAX_KEEP;
  const dirty = frequency !== schedule.frequency || keepCount !== schedule.keepCount;

  return (
    <Section
      title={t("backup.schedule.title")}
      description={t("backup.schedule.description")}
      testId="backup-schedule"
    >
      <form
        noValidate
        aria-busy={save.isPending}
        onSubmit={(event) => {
          event.preventDefault();
          if (!validKeep || save.isPending) {
            return;
          }
          feedback.clear();
          save.mutate(
            { frequency, keepCount },
            {
              onSuccess: () => {
                feedback.succeed("saved");
              },
              onError: feedback.fail,
            },
          );
        }}
      >
        <Flex vertical gap={token.margin}>
          <FeedbackAlerts feedback={feedback} />
          <Flex gap={token.marginLG} wrap>
            <Flex vertical gap={token.marginXXS} style={{ minWidth: 220 }}>
              <Typography.Text strong id={`${id}-frequency`}>
                {t("backup.schedule.frequency")}
              </Typography.Text>
              <Select<BackupFrequency>
                aria-labelledby={`${id}-frequency`}
                data-testid="backup-frequency"
                value={frequency}
                onChange={setFrequency}
                options={FREQUENCIES.map((value) => ({
                  value,
                  label: t(`backup.frequency.${value}`),
                }))}
              />
            </Flex>
            <Flex vertical gap={token.marginXXS} style={{ minWidth: 160 }}>
              <Typography.Text strong id={`${id}-keep`}>
                {t("backup.schedule.keepCount")}
              </Typography.Text>
              <InputNumber<number>
                aria-labelledby={`${id}-keep`}
                data-testid="backup-keep-count"
                min={MIN_KEEP}
                max={MAX_KEEP}
                precision={0}
                value={keepCount}
                disabled={frequency === "off"}
                status={validKeep ? "" : "error"}
                onChange={setKeepCount}
                style={{ width: "100%" }}
              />
            </Flex>
          </Flex>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {t("backup.schedule.hint", { max: MAX_KEEP })}
          </Typography.Text>
          <FormActions>
            <SavedStatus feedback={feedback} dirty={dirty} noticeKey="backup.schedule.saved" />
            <Button
              type="primary"
              htmlType="submit"
              icon={<IconDeviceFloppy {...ICON} />}
              loading={save.isPending}
              disabled={!dirty || !validKeep}
            >
              {t("backup.schedule.save")}
            </Button>
          </FormActions>
        </Flex>
      </form>
    </Section>
  );
}

function BackupList({ backups, directory }: { backups: Backup[]; directory: string }) {
  const { t, i18n } = useTranslation("admin");
  const { token } = theme.useToken();
  const create = useCreateBackup();
  const download = useDownloadBackup();
  const remove = useDeleteBackup();
  const [deleting, setDeleting] = useState<Backup | null>(null);
  const failure = create.error ?? download.error ?? remove.error;

  const columns: TableColumnsType<Backup> = [
    {
      key: "name",
      title: t("backup.list.columns.name"),
      render: (_, backup) => (
        <Flex vertical gap={2} style={{ minWidth: 0 }}>
          <Typography.Text style={{ fontFamily: token.fontFamilyCode, fontSize: token.fontSizeSM }}>
            {backup.name}
          </Typography.Text>
          <span>
            <Tag color={backup.automatic ? "blue" : "default"} style={{ marginInlineEnd: 0 }}>
              {backup.automatic ? t("backup.list.automatic") : t("backup.list.manual")}
            </Tag>
          </span>
        </Flex>
      ),
    },
    {
      key: "createdAt",
      title: t("backup.list.columns.createdAt"),
      width: 190,
      render: (_, backup) => <DateTimeText value={backup.createdAt} />,
    },
    {
      key: "size",
      title: t("backup.list.columns.size"),
      width: 110,
      align: "end",
      render: (_, backup) => formatBytes(backup.sizeBytes, i18n.language),
    },
    {
      key: "actions",
      title: <ActionsHeader label={t("backup.list.columns.actions")} />,
      width: 96,
      align: "end",
      render: (_, backup) => (
        <Flex justify="end" gap={2}>
          <Tooltip title={t("backup.list.download")}>
            <Button
              type="text"
              size="small"
              icon={<IconDownload {...ICON} />}
              aria-label={t("backup.list.downloadNamed", { name: backup.name })}
              loading={download.isPending && download.variables === backup.name}
              onClick={() => {
                create.reset();
                remove.reset();
                download.mutate(backup.name);
              }}
            />
          </Tooltip>
          <Tooltip title={t("backup.list.delete")}>
            <Button
              type="text"
              size="small"
              danger
              icon={<IconTrash {...ICON} />}
              aria-label={t("backup.list.deleteNamed", { name: backup.name })}
              onClick={() => {
                setDeleting(backup);
              }}
            />
          </Tooltip>
        </Flex>
      ),
    },
  ];

  return (
    <Section
      title={t("backup.list.title")}
      description={t("backup.list.description")}
      testId="backup-list"
      extra={
        <Button
          type="primary"
          icon={<IconDatabaseExport {...ICON} />}
          loading={create.isPending}
          data-testid="backup-now"
          onClick={() => {
            download.reset();
            remove.reset();
            create.mutate();
          }}
        >
          {t("backup.list.create")}
        </Button>
      }
    >
      <Flex vertical gap={token.margin}>
        {failure === null ? null : <ErrorAlert error={failure} />}
        <Table<Backup>
          rowKey="name"
          size="middle"
          columns={columns}
          dataSource={backups}
          pagination={false}
          scroll={{ x: 640, y: 360 }}
          locale={{ emptyText: t("backup.list.empty") }}
        />
        <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
          {t("backup.list.location")}{" "}
          <Typography.Text code copyable style={{ fontSize: token.fontSizeSM }}>
            {directory}
          </Typography.Text>
        </Typography.Text>
        <Alert
          type="warning"
          showIcon
          title={t("backup.restore.title")}
          description={
            <Flex vertical gap={token.marginXXS}>
              <span>{t("backup.restore.contents")}</span>
              <span>{t("backup.restore.steps")}</span>
              <span>{t("backup.restore.storage")}</span>
            </Flex>
          }
        />
      </Flex>
      <ConfirmDialog
        open={deleting !== null}
        icon={IconTrash}
        danger
        title={t("backup.delete.title")}
        description={t("backup.delete.description", { name: deleting?.name ?? "" })}
        confirmLabel={t("backup.delete.confirm")}
        loading={remove.isPending}
        onCancel={() => {
          setDeleting(null);
        }}
        onConfirm={() => {
          if (deleting === null) {
            return;
          }
          create.reset();
          download.reset();
          remove.mutate(deleting.name, {
            onSettled: () => {
              setDeleting(null);
            },
          });
        }}
      />
    </Section>
  );
}
