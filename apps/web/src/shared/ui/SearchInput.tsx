import { IconSearch } from "@tabler/icons-react";
import { type GetProps, Input } from "antd";
import { useTranslation } from "react-i18next";

type SearchProps = GetProps<typeof Input.Search>;

/**
 * The list pages' search field. Its button is named in the user's language
 * (antd's own icon is labelled "search" in English); the focus ring is the
 * theme's, the same on every field (see `focusRing`).
 */
export function SearchInput(props: SearchProps) {
  const { t } = useTranslation("common");
  return (
    <Input.Search
      {...props}
      searchIcon={
        <IconSearch role="img" aria-label={t("search.submit")} width="1em" height="1em" />
      }
    />
  );
}
