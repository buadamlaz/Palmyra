import { IconLogin2 } from "@tabler/icons-react";
import { Button, Flex, theme, Typography } from "antd";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

export interface HomePageProps {
  /** The instance brand (logo and name), drawn large. */
  brand: ReactNode;
  onSignIn: () => void;
}

/**
 * The public home page at `/`, as in Palmr v3: the brand, what the instance
 * is for, the way in and a word on privacy. No outside links.
 */
export function HomePage({ brand, onSignIn }: HomePageProps) {
  const { t } = useTranslation("public");
  const { token } = theme.useToken();
  return (
    <section
      data-testid="home-page"
      style={{
        position: "relative",
        width: "100%",
        maxWidth: 880,
        alignSelf: "center",
        textAlign: "center",
        paddingBlock: `clamp(${String(token.paddingLG)}px, 8vh, ${String(token.paddingXL * 3)}px)`,
      }}
    >
      {/* Soft brand-coloured light behind the words (theme tokens: follows light and dark). */}
      <div
        aria-hidden="true"
        style={{
          position: "absolute",
          inset: "-10% -20%",
          zIndex: 0,
          pointerEvents: "none",
          background: `radial-gradient(ellipse at 50% 35%, ${token.colorPrimaryBg} 0%, transparent 62%)`,
        }}
      />
      <Flex
        vertical
        align="center"
        gap={token.marginLG}
        style={{ position: "relative", zIndex: 1 }}
      >
        {brand}
        <Typography.Title
          level={1}
          style={{
            margin: 0,
            fontSize: "clamp(34px, 6vw, 60px)",
            lineHeight: 1.08,
            fontWeight: 800,
            letterSpacing: "-0.025em",
          }}
        >
          <span style={{ display: "block", color: token.colorPrimary }}>{t("home.titleLead")}</span>
          <span style={{ display: "block" }}>{t("home.titleTail")}</span>
        </Typography.Title>
        <Typography.Paragraph
          type="secondary"
          style={{ margin: 0, maxWidth: 640, fontSize: "clamp(16px, 2vw, 19px)", lineHeight: 1.6 }}
        >
          {t("home.description")}
        </Typography.Paragraph>
        <Button
          type="primary"
          size="large"
          icon={<IconLogin2 aria-hidden="true" focusable="false" width={18} height={18} />}
          onClick={onSignIn}
          style={{ paddingInline: token.paddingXL, marginTop: token.marginXS }}
        >
          {t("home.signIn")}
        </Button>
        <Typography.Paragraph
          data-testid="home-privacy"
          style={{
            maxWidth: 460,
            margin: 0,
            color: token.colorTextTertiary,
            fontSize: token.fontSizeSM,
          }}
        >
          {t("home.privacy")}
        </Typography.Paragraph>
      </Flex>
    </section>
  );
}
