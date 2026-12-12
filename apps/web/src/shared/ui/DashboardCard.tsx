import { Button, Card, Flex, theme, Typography } from "antd";
import type { ReactNode } from "react";
import { useNavigate } from "react-router";

/**
 * A titled card of the overview page, with an optional "see all" link in
 * its corner. Lives in shared so every feature's overview card looks alike.
 */
export function DashboardCard({
  icon,
  title,
  allLabel,
  allTo,
  children,
  testId,
}: {
  icon: ReactNode;
  title: string;
  allLabel?: string;
  allTo?: string;
  children: ReactNode;
  testId?: string;
}) {
  const { token } = theme.useToken();
  const navigate = useNavigate();
  return (
    <Card {...(testId === undefined ? {} : { "data-testid": testId })}>
      <Flex vertical gap={token.margin}>
        <Flex align="center" gap={token.marginSM}>
          <Typography.Title
            level={2}
            style={{
              margin: 0,
              flex: 1,
              minWidth: 0,
              fontSize: token.fontSizeHeading4,
              display: "flex",
              alignItems: "center",
              gap: token.marginXS,
            }}
          >
            {icon}
            {title}
          </Typography.Title>
          {allLabel === undefined || allTo === undefined ? null : (
            <Button
              size="small"
              onClick={() => {
                void navigate(allTo);
              }}
            >
              {allLabel}
            </Button>
          )}
        </Flex>
        {children}
      </Flex>
    </Card>
  );
}
