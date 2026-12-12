import { IconSearch } from "@tabler/icons-react";
import { ConfigProvider, type GetProps, Input, theme } from "antd";
import { useTranslation } from "react-i18next";

type SearchProps = GetProps<typeof Input.Search>;

/**
 * The list pages' search field. Its button is named in the user's language
 * (antd's own icon is labelled "search" in English) and the field gets a
 * clearly visible focus ring in the brand colour.
 */
export function SearchInput(props: SearchProps) {
  const { t } = useTranslation("common");
  const { token } = theme.useToken();
  return (
    <ConfigProvider
      theme={{
        components: {
          Input: {
            activeBorderColor: token.colorPrimary,
            activeShadow: `0 0 0 ${String(token.controlOutlineWidth)}px ${token.colorPrimary}`,
          },
        },
      }}
    >
      <Input.Search
        {...props}
        searchIcon={
          <IconSearch role="img" aria-label={t("search.submit")} width="1em" height="1em" />
        }
      />
    </ConfigProvider>
  );
}
