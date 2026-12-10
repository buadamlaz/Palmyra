import { Button, Card, Flex, Progress, Skeleton, theme, Typography } from "antd";
import { IconDatabaseCog, IconRefresh } from "@tabler/icons-react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { formatBytes } from "../../../shared/format/bytes";
import { useUsage } from "../api/queries";

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

/** Palmr v3's storage card: total, a usage bar, then used and available space. */
export function StorageCard() {
  const { t, i18n } = useTranslation("overview");
  const { token } = theme.useToken();
  const usage = useUsage();
  const bytes = (value: number) => formatBytes(value, i18n.language);
  const quota = usage.data?.quotaBytes ?? null;
  const total =
    usage.data === undefined ? "--" : quota === null ? t("storage.unlimited") : bytes(quota);

  return (
    <Card data-testid="storage-card">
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
        {usage.isError ? (
          <Flex vertical gap={token.marginSM} align="flex-start">
            <ErrorAlert error={usage.error} />
            <Button
              icon={<IconRefresh {...ICON} />}
              onClick={() => {
                void usage.refetch();
              }}
            >
              {t("storage.retry")}
            </Button>
          </Flex>
        ) : usage.data === undefined ? (
          <Skeleton active title={false} paragraph={{ rows: 2 }} />
        ) : (
          <Flex vertical gap={token.marginXS}>
            {quota === null ? null : (
              <Progress
                percent={quota === 0 ? 100 : Math.min(100, (usage.data.usedBytes / quota) * 100)}
                showInfo={false}
                aria-label={t("storage.title")}
                strokeColor={usage.data.usedBytes > quota ? token.colorWarning : token.colorPrimary}
              />
            )}
            <Flex justify="space-between" gap={token.marginSM} wrap>
              <Typography.Text type="secondary" data-testid="storage-used">
                {t("storage.used", { size: bytes(usage.data.usedBytes) })}
              </Typography.Text>
              {quota === null ? null : (
                <Typography.Text type="secondary" data-testid="storage-available">
                  {t("storage.available", {
                    size: bytes(Math.max(0, quota - usage.data.usedBytes)),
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
