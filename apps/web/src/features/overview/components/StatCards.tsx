import { Card, Skeleton, Statistic, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import { useOverview } from "../api/queries";

type StatKey = "files" | "shares" | "downloads" | "received";

interface Stat {
  key: StatKey;
  value: number;
  note: string;
}

const KEYS: readonly StatKey[] = ["files", "shares", "downloads", "received"];

/** Four figures under the storage card: files, shares, downloads, received. */
export function StatCards() {
  const { t, i18n } = useTranslation("overview");
  const { token } = theme.useToken();
  const overview = useOverview();
  const number = (value: number) => new Intl.NumberFormat(i18n.language).format(value);

  if (overview.isError) {
    return (
      <ErrorAlert
        error={overview.error}
        onRetry={() => {
          void overview.refetch();
        }}
      />
    );
  }
  const data = overview.data;
  const stats: Stat[] | null =
    data === undefined
      ? null
      : [
          {
            key: "files",
            value: data.fileCount,
            note: t("stats.filesNote", {
              n: number(data.filesAddedLast7Days),
              count: data.filesAddedLast7Days,
            }),
          },
          {
            key: "shares",
            value: data.activeShares,
            note: t("stats.sharesNote", {
              n: number(data.sharesExpiringSoon),
              count: data.sharesExpiringSoon,
            }),
          },
          {
            key: "downloads",
            value: data.shareDownloads,
            note: t("stats.downloadsNote", { n: number(data.shareViews), count: data.shareViews }),
          },
          {
            key: "received",
            value: data.receivedFiles,
            note: t("stats.receivedNote", {
              n: number(data.activeReceiveLinks),
              count: data.activeReceiveLinks,
            }),
          },
        ];

  return (
    <div
      data-testid="overview-stats"
      style={{
        display: "grid",
        gridTemplateColumns: "repeat(auto-fit, minmax(200px, 1fr))",
        gap: token.margin,
      }}
    >
      {KEYS.map((key) => {
        const stat = stats?.find((item) => item.key === key);
        return (
          <Card key={key} size="small" data-testid={`stat-${key}`}>
            {stat === undefined ? (
              <Skeleton active title={false} paragraph={{ rows: 2 }} />
            ) : (
              <>
                <Statistic
                  title={t(`stats.${key}`)}
                  value={stat.value}
                  formatter={(value) => number(Number(value))}
                />
                <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                  {stat.note}
                </Typography.Text>
              </>
            )}
          </Card>
        );
      })}
    </div>
  );
}
