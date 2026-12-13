import { Skeleton } from "antd";
import { ErrorAlert } from "../../../shared/errors";
import { usePreferences, useProfile } from "../api/queries";
import { LanguageSelect } from "../components/LanguageForm";
import { ProfileForm } from "../components/ProfileForm";

export interface ProfilePageProps {
  locales: readonly string[];
  defaultLocale: string;
}

export function ProfilePage({ locales, defaultLocale }: ProfilePageProps) {
  const profile = useProfile();
  const preferences = usePreferences();
  if (profile.data !== undefined) {
    return (
      <ProfileForm
        key={profile.data.id}
        profile={profile.data}
        language={
          preferences.data === undefined ? (
            preferences.isError ? (
              <ErrorAlert error={preferences.error} />
            ) : (
              <Skeleton.Input active block />
            )
          ) : (
            <LanguageSelect
              preferences={preferences.data}
              locales={locales}
              defaultLocale={defaultLocale}
            />
          )
        }
      />
    );
  }
  return profile.isError ? <ErrorAlert error={profile.error} /> : <Skeleton active />;
}
