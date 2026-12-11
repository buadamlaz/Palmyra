import type { ReactNode } from "react";
import { useEffectiveSettings } from "../api/queries";
import { PasswordSection } from "../components/PasswordForm";

export interface SecurityPageProps {
  canChangePassword: boolean;
  hasLocalPassword: boolean;
  children?: ReactNode;
}

/** The password card followed by the other sign-in cards, each its own card. */
export function SecurityPage({ canChangePassword, hasLocalPassword, children }: SecurityPageProps) {
  const settings = useEffectiveSettings();
  return (
    <>
      <PasswordSection
        canChangePassword={canChangePassword}
        hasLocalPassword={hasLocalPassword}
        passwordMinLength={settings.data?.passwordMinLength}
      />
      {children}
    </>
  );
}
