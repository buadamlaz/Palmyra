import { Flex, theme, Typography } from "antd";
import { useBootState } from "../bootstrap/bootState";
import { PALMYRA_REPOSITORY_URL, POWERED_BY_TEXT } from "./ShellFooter";

/**
 * The footer of the public pages, as in Palmr v3: the credit centred and the
 * version under it. The version shows only while the administrator keeps it
 * on (the server then leaves it out of the bootstrap).
 */
export function PublicFooter() {
  const { bootstrap } = useBootState();
  const { token } = theme.useToken();
  const version = bootstrap.version?.trim() ?? "";
  const showPoweredBy = bootstrap.poweredByVisible;
  if (version.length === 0 && !showPoweredBy) {
    return null;
  }
  return (
    <footer
      data-testid="app-footer"
      style={{ paddingBlock: token.padding, paddingInline: token.padding, textAlign: "center" }}
    >
      <Flex vertical align="center" gap={2}>
        {showPoweredBy ? (
          <Typography.Link
            href={PALMYRA_REPOSITORY_URL}
            target="_blank"
            rel="noreferrer"
            data-testid="powered-by"
            style={{ fontSize: token.fontSizeSM, color: token.colorTextSecondary }}
          >
            {POWERED_BY_TEXT}
          </Typography.Link>
        ) : null}
        {version.length === 0 ? null : (
          <Typography.Text
            type="secondary"
            data-testid="app-version"
            style={{ fontFamily: token.fontFamilyCode, fontSize: 11 }}
          >
            <bdi dir="ltr">{version}</bdi>
          </Typography.Text>
        )}
      </Flex>
    </footer>
  );
}
