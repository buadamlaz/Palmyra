import { Skeleton } from "antd";
import { ErrorAlert } from "../../../shared/errors";
import { usePreferences } from "../api/queries";
import { AppearanceForm } from "../components/AppearanceForm";
import type { AccentPreset } from "../types";

export interface AppearancePageProps {
  accents: readonly AccentPreset[];
}

export function AppearancePage({ accents }: AppearancePageProps) {
  const preferences = usePreferences();
  if (preferences.data !== undefined) {
    return <AppearanceForm preferences={preferences.data} accents={accents} />;
  }
  return preferences.isError ? <ErrorAlert error={preferences.error} /> : <Skeleton active />;
}
