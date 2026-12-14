import { theme, Typography } from "antd";
import { type CSSProperties, useState } from "react";
import { brandingAssetUrl, useBrandingRevision } from "../../shared/api/brandingRevision";
import { UserText } from "../../shared/ui/UserText";

export interface AppBrandProps {
  appName: string;
  logoUrl: string | null;
  logoSize?: number;
  showName?: boolean;
  nameFontSize?: number;
  testId?: string;
  style?: CSSProperties;
}

export function AppBrand({
  appName,
  logoUrl,
  logoSize = 32,
  showName = true,
  nameFontSize,
  testId,
  style,
}: AppBrandProps) {
  const { token } = theme.useToken();
  const revision = useBrandingRevision();
  const src = logoUrl === null ? null : brandingAssetUrl(logoUrl, revision);
  // Remembers which address failed, so a replaced logo gets a fresh chance.
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const showLogo = src !== null && src !== failedSrc;
  return (
    <div
      {...(testId === undefined ? {} : { "data-testid": testId })}
      style={{
        display: "flex",
        alignItems: "center",
        gap: token.marginSM,
        minWidth: 0,
        ...style,
      }}
    >
      {showLogo ? (
        <img
          src={src}
          alt=""
          width={logoSize}
          height={logoSize}
          style={{ borderRadius: token.borderRadiusLG, objectFit: "contain", flex: "none" }}
          onError={() => {
            setFailedSrc(src);
          }}
        />
      ) : null}
      {showName ? (
        <Typography.Text
          strong
          style={{
            minWidth: 0,
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
            fontSize: nameFontSize ?? token.fontSizeLG,
            lineHeight: nameFontSize === undefined ? token.lineHeightLG : 1.2,
            fontWeight: 650,
            letterSpacing: "-0.015em",
          }}
        >
          <UserText>{appName}</UserText>
        </Typography.Text>
      ) : null}
    </div>
  );
}
