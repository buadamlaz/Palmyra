import { Flex, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { useServerDisk, useUsage } from "../../features/overview";
import { formatBytes } from "../../shared/format/bytes";

/**
 * The slim storage meter at the foot of the side menu, as in the design
 * package: a label, the percentage, a thin bar and one line of figures.
 * Administrators see the server disk; everyone else their own quota.
 * The details live on the dashboard.
 */
export function SiderStorage({ isAdmin }: { isAdmin: boolean }) {
  const { t, i18n } = useTranslation("overview");
  const { token } = theme.useToken();
  const usage = useUsage();
  const disk = useServerDisk(isAdmin);
  const size = (bytes: number) => formatBytes(bytes, i18n.language);

  let used: number;
  let total: number | null;
  const capacity = disk.data;
  if (capacity?.totalBytes != null && capacity.usedBytes != null) {
    used = capacity.usedBytes;
    total = capacity.totalBytes;
  } else if (usage.data !== undefined) {
    used = usage.data.usedBytes;
    total = usage.data.quotaBytes;
  } else {
    return null;
  }

  const ratio = total === null || total === 0 ? null : Math.min(1, used / total);
  const bar =
    ratio === null || ratio < 0.75
      ? token.colorPrimary
      : ratio < 0.9
        ? token.colorWarning
        : token.colorError;
  const small = { fontSize: token.fontSizeSM } as const;

  return (
    <Flex
      vertical
      gap={token.marginXS}
      data-testid="sider-storage"
      data-source={capacity?.totalBytes != null ? "disk" : "quota"}
      style={{
        padding: token.paddingSM,
        borderRadius: token.borderRadiusLG,
        background: token.colorFillTertiary,
        fontSize: token.fontSizeSM,
      }}
    >
      <Flex justify="space-between" align="center">
        <Typography.Text strong style={small}>
          {t("storage.short")}
        </Typography.Text>
        {ratio === null ? null : (
          <Typography.Text type="secondary" style={small}>
            {new Intl.NumberFormat(i18n.language, { style: "percent" }).format(ratio)}
          </Typography.Text>
        )}
      </Flex>
      {ratio === null ? null : (
        <div
          role="progressbar"
          aria-label={t("storage.title")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(ratio * 100)}
          style={{
            height: 4,
            borderRadius: 4,
            overflow: "hidden",
            background: token.colorFillSecondary,
          }}
        >
          <i
            style={{
              display: "block",
              height: "100%",
              width: `${String(ratio * 100)}%`,
              borderRadius: 4,
              background: bar,
            }}
          />
        </div>
      )}
      <Typography.Text type="secondary" style={small}>
        {total === null
          ? `${t("storage.used", { size: size(used) })} · ${t("storage.unlimited")}`
          : t("storage.usedOf", { used: size(used), total: size(total) })}
      </Typography.Text>
    </Flex>
  );
}
