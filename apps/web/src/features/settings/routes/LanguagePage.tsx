import { Skeleton } from "antd";
import { ErrorAlert } from "../../../shared/errors";
import { usePreferences } from "../api/queries";
import { LanguageForm } from "../components/LanguageForm";

export interface LanguagePageProps {
  locales: readonly string[];
  defaultLocale: string;
}

export function LanguagePage({ locales, defaultLocale }: LanguagePageProps) {
  const preferences = usePreferences();
  if (preferences.data !== undefined) {
    return (
      <LanguageForm
        preferences={preferences.data}
        locales={locales}
        defaultLocale={defaultLocale}
      />
    );
  }
  return preferences.isError ? <ErrorAlert error={preferences.error} /> : <Skeleton active />;
}
