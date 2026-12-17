import { IconPlayerPause, IconPlayerPlay } from "@tabler/icons-react";
import { Button, Card, Flex, Statistic, theme, Typography } from "antd";
import type { ReactNode } from "react";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** One figure of a link's details: files, size, views, uploaders… */
export interface LinkStat {
  key: string;
  label: string;
  value: string | number;
  /** A limit, shown after the value as "/ limit". */
  limit?: string | null;
}

/**
 * The figures of a share or receive link: equal cards in one row (two by two
 * on a narrow screen), then the link's dates on one quiet line.
 */
export function LinkStats({
  stats,
  meta,
}: {
  stats: readonly LinkStat[];
  meta: readonly string[];
}) {
  const { token } = theme.useToken();
  return (
    <Flex vertical gap={token.marginSM}>
      <Flex gap={token.marginSM} wrap data-testid="link-stats">
        {stats.map((stat) => (
          <Card key={stat.key} size="small" style={{ flex: "1 1 120px", minWidth: 0 }}>
            <Statistic
              title={stat.label}
              value={stat.value}
              suffix={
                stat.limit === undefined || stat.limit === null ? undefined : `/ ${stat.limit}`
              }
            />
          </Card>
        ))}
      </Flex>
      <Flex gap={`${String(token.marginXXS)}px ${String(token.margin)}px`} wrap>
        {meta.map((line) => (
          <Typography.Text key={line} type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {line}
          </Typography.Text>
        ))}
      </Flex>
    </Flex>
  );
}

/**
 * Pauses a live link or lets a paused one work again. Its own colours, so it
 * never reads like the dialog's green primary button.
 */
export function LinkToggleButton({
  active,
  loading,
  pauseLabel,
  resumeLabel,
  onToggle,
}: {
  active: boolean;
  loading: boolean;
  pauseLabel: string;
  resumeLabel: string;
  onToggle: () => void;
}) {
  return (
    <Button
      color={active ? "orange" : "primary"}
      variant="outlined"
      loading={loading}
      icon={active ? <IconPlayerPause {...ICON} /> : <IconPlayerPlay {...ICON} />}
      onClick={onToggle}
      data-testid="link-toggle"
    >
      {active ? pauseLabel : resumeLabel}
    </Button>
  );
}

/** The header of a folded section: its icon and name, as in the link forms. */
export function SectionLabel({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <Flex align="center" gap={8}>
      {icon}
      <Typography.Text strong>{children}</Typography.Text>
    </Flex>
  );
}

/** The quiet summary on the right of a folded section's header. */
export function SectionSummary({ children }: { children: ReactNode }) {
  const { token } = theme.useToken();
  return (
    <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
      {children}
    </Typography.Text>
  );
}
