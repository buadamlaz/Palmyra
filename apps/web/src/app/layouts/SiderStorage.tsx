import { Flex, Progress, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { useUsage } from "../../features/overview";
import { formatBytes } from "../../shared/format/bytes";

/** The storage summary at the foot of the side menu, as in the design package. */
export function SiderStorage() {
  const { t, i18n } = useTranslation("overview");
  const { token } = theme.useToken();
  const usage = useUsage();
  if (usage.data === undefined) {
    return null;
  }
  const { usedBytes, quotaBytes } = usage.data;
  const used = formatBytes(usedBytes, i18n.language);
  const percent =
    quotaBytes === null || quotaBytes === 0
      ? null
      : Math.min(100, Math.round((usedBytes / quotaBytes) * 100));
  return (
    <Flex
      vertical
      gap={token.marginXS}
      data-testid="sider-storage"
      style={{
        padding: token.paddingSM,
        borderRadius: token.borderRadiusLG,
        background: token.colorFillTertiary,
        fontSize: token.fontSizeSM,
      }}
    >
      <Flex justify="space-between" align="center">
        <Typography.Text strong style={{ fontSize: token.fontSizeSM }}>
          {t("storage.title")}
        </Typography.Text>
        {percent === null ? null : (
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {`${String(percent)}%`}
          </Typography.Text>
        )}
      </Flex>
      {percent === null ? null : (
        <Progress percent={percent} showInfo={false} size="small" style={{ margin: 0 }} />
      )}
      <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
        {`${t("storage.used", { size: used })} · ${
          quotaBytes === null
            ? t("storage.unlimited")
            : t("storage.total", { size: formatBytes(quotaBytes, i18n.language) })
        }`}
      </Typography.Text>
    </Flex>
  );
}
