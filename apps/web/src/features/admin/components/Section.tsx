import { Card, Flex, theme, Typography } from "antd";
import { type ReactNode, useContext, useId } from "react";
import { SettingsGroupTitle } from "./SettingsGroup";

interface SectionProps {
  title: string;
  description?: string;
  extra?: ReactNode;
  children: ReactNode;
  testId?: string;
  tone?: "default" | "danger";
}

export function Section({
  title,
  description,
  extra,
  children,
  testId,
  tone = "default",
}: SectionProps) {
  const { token } = theme.useToken();
  const titleId = useId();
  const groupTitle = useContext(SettingsGroupTitle);
  const nested = groupTitle !== null;
  // Inside a group the section is part of the group's card; a heading that
  // would only repeat the group's is kept for assistive technology alone.
  const repeatsGroup = nested && groupTitle === title;
  const content = (
    <section aria-labelledby={titleId} data-testid={testId}>
      <Flex
        justify="space-between"
        align="flex-start"
        gap={token.marginSM}
        wrap
        style={{ marginBottom: repeatsGroup && extra === undefined ? 0 : token.margin }}
      >
        <Flex vertical gap={2} style={{ minWidth: 0, flex: "1 1 240px" }}>
          <Typography.Title
            level={3}
            id={titleId}
            style={
              repeatsGroup ? HIDDEN : { margin: 0, fontSize: token.fontSizeLG, fontWeight: 600 }
            }
          >
            {title}
          </Typography.Title>
          {description === undefined || repeatsGroup ? null : (
            <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
              {description}
            </Typography.Text>
          )}
        </Flex>
        {extra}
      </Flex>
      {children}
    </section>
  );
  if (nested && tone === "default") {
    return content;
  }
  return (
    <Card
      variant="outlined"
      styles={{ body: { padding: token.paddingLG } }}
      {...(tone === "danger" ? { style: { borderColor: token.colorErrorBorder } } : {})}
    >
      {content}
    </Card>
  );
}

const HIDDEN = {
  position: "absolute",
  width: 1,
  height: 1,
  margin: -1,
  padding: 0,
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
  border: 0,
} as const;
