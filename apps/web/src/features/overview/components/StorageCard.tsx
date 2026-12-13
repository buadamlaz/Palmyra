import { Button, Card, Flex, Progress, Skeleton, theme, Typography } from "antd";
import { IconDatabaseCog, IconRefresh } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { useServerDisk, useUsage } from "../api/queries";
import { FormActions } from "../../../shared/ui/FormActions";

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

interface Figures {
  used: number;
  /** `null` is Unlimited. */
  total: number | null;
}

/**
 * Palmr v3's storage card: total, a usage bar, then used and available space.
 * Administrators see the server disk, as in v3; everyone else their quota.
 */
export function StorageCard({ isAdmin = false }: { isAdmin?: boolean }) {
  const { t, i18n } = useTranslation("overview");
  const { token } = theme.useToken();
  const usage = useUsage();
  const disk = useServerDisk(isAdmin);
  const bytes = (value: number) => formatBytes(value, i18n.language);

  const capacity = disk.data;
  const fromDisk = capacity?.totalBytes != null && capacity.usedBytes != null;
  const waitingForDisk = isAdmin && disk.isPending;
  const figures: Figures | null =
    fromDisk && capacity.totalBytes != null && capacity.usedBytes != null
      ? { used: capacity.usedBytes, total: capacity.totalBytes }
      : usage.data === undefined || waitingForDisk
        ? null
        : { used: usage.data.usedBytes, total: usage.data.quotaBytes };
  const failed = !fromDisk && usage.isError;

  const total =
    figures === null
      ? "--"
      : figures.total === null
        ? t("storage.unlimited")
        : bytes(figures.total);
  const percent =
    figures?.total == null
      ? null
      : figures.total === 0
        ? 100
        : Math.min(100, (figures.used / figures.total) * 100);

  return (
    <Card data-testid="storage-card" data-source={fromDisk ? "disk" : "quota"}>
      <Flex vertical gap={token.margin}>
        <Flex align="center" justify="space-between" gap={token.marginSM} wrap>
          <Typography.Title
            level={2}
            style={{
              margin: 0,
              fontSize: token.fontSizeHeading4,
              display: "flex",
              alignItems: "center",
              gap: token.marginXS,
            }}
          >
            <span style={{ display: "inline-flex", color: token.colorTextSecondary }}>
              <IconDatabaseCog {...ICON} />
            </span>
            {t("storage.title")}
          </Typography.Title>
          <Typography.Text type="secondary">{t("storage.total", { size: total })}</Typography.Text>
        </Flex>
        {failed ? (
          <Flex vertical gap={token.marginSM}>
            <ErrorAlert error={usage.error} />
            <FormActions>
              <Button
                icon={<IconRefresh {...ICON} />}
                onClick={() => {
                  void usage.refetch();
                }}
              >
                {t("storage.retry")}
              </Button>
            </FormActions>
          </Flex>
        ) : figures === null ? (
          <Skeleton active title={false} paragraph={{ rows: 2 }} />
        ) : (
          <Flex vertical gap={token.marginXS}>
            {percent === null ? null : (
              <Progress
                percent={percent}
                showInfo={false}
                aria-label={t("storage.title")}
                railColor={token.colorPrimaryBg}
                strokeColor={percent >= 90 ? token.colorWarning : token.colorPrimary}
              />
            )}
            <Flex justify="space-between" gap={token.marginSM} wrap>
              <Typography.Text data-testid="storage-used">
                {t("storage.used", { size: bytes(figures.used) })}
              </Typography.Text>
              {figures.total === null ? null : (
                <Typography.Text data-testid="storage-available">
                  {t("storage.available", {
                    size: bytes(
                      fromDisk && capacity.availableBytes != null
                        ? capacity.availableBytes
                        : Math.max(0, figures.total - figures.used),
                    ),
                  })}
                </Typography.Text>
              )}
            </Flex>
          </Flex>
        )}
      </Flex>
    </Card>
  );
}
