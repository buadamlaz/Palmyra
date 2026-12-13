import { useQueryClient } from "@tanstack/react-query";
import { IconPalette, IconUser } from "@tabler/icons-react";
import { Flex, theme } from "antd";
import { type ReactNode, useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, type RouteObject, useLocation } from "react-router";
import { IdentityLinks, TrustedDevices, TwoFactorSettings } from "../../features/auth";
import {
  AppearancePage,
  LanguagePage,
  ProfilePage,
  SecurityPage,
  SessionsPage,
  SettingsLayout,
} from "../../features/settings";
import { useBootState } from "../bootstrap/bootState";
import { offeredProviders } from "../bootstrap/queries";
import { isLocaleCode } from "../i18n/catalog";
import { AppPageHeader } from "../layouts/AppPageHeader";
import { reconcileSignedIn } from "../session/authReconciliation";
import { endLocalSession } from "../session/useSignOut";
import { accentSwatches } from "../theme/appearance";
import { PATHS } from "./paths";
import { useCallbackError } from "./useCallbackError";

const ICON = { "aria-hidden": true, focusable: "false", width: 20, height: 20 } as const;

function CardStack({ children }: { children: ReactNode }) {
  const { token } = theme.useToken();
  return (
    <Flex vertical gap={token.marginLG}>
      {children}
    </Flex>
  );
}

function AppearanceRoute() {
  const { t } = useTranslation("settings");
  const { bootstrap } = useBootState();
  const accents = useMemo(() => accentSwatches(bootstrap.primaryColor), [bootstrap.primaryColor]);
  return (
    <CardStack>
      <AppPageHeader icon={<IconPalette {...ICON} />} title={t("sections.appearance")} />
      <AppearancePage accents={accents} />
    </CardStack>
  );
}

/**
 * The Palmr v3 profile page: every personal card on one page, from the
 * name to the signed-in sessions.
 */
function ProfileRoute() {
  const { t } = useTranslation("settings");
  const client = useQueryClient();
  const { bootstrap, me } = useBootState();
  const hasLocalPassword = me?.capabilities.hasLocalPassword ?? false;
  const onEnabled = useCallback(() => reconcileSignedIn(client), [client]);
  const onSignedOutEverywhere = useCallback(() => endLocalSession(client), [client]);
  const callbackError = useCallbackError();
  const locales = useMemo(
    () => bootstrap.supportedLocales.filter(isLocaleCode),
    [bootstrap.supportedLocales],
  );
  return (
    <CardStack>
      <AppPageHeader icon={<IconUser {...ICON} />} title={t("sections.profile")} />
      <ProfilePage />
      <LanguagePage locales={locales} defaultLocale={bootstrap.defaultLocale} />
      <SecurityPage
        canChangePassword={me?.capabilities.canChangePassword ?? false}
        hasLocalPassword={hasLocalPassword}
      >
        <TwoFactorSettings
          appName={bootstrap.appName}
          hasLocalPassword={hasLocalPassword}
          onEnabled={onEnabled}
          onSignedOutEverywhere={onSignedOutEverywhere}
        />
        <IdentityLinks
          providers={offeredProviders(bootstrap)}
          callbackError={callbackError}
          onUnlinked={onSignedOutEverywhere}
        />
        <TrustedDevices />
      </SecurityPage>
      <SessionsPage onCurrentSessionEnded={onSignedOutEverywhere} />
    </CardStack>
  );
}

/**
 * Security and sessions now live on the profile page. Their old addresses
 * still work, and keep their query, because the server sends provider-link
 * results to `/settings/security`.
 */
function ToProfile() {
  const { search, hash } = useLocation();
  return <Navigate to={{ pathname: PATHS.settingsProfile, search, hash }} replace />;
}

export const settingsRoutes: RouteObject[] = [
  {
    path: PATHS.settings,
    element: <SettingsLayout />,
    children: [
      { index: true, element: <Navigate to={PATHS.settingsProfile} replace /> },
      { path: "profile", element: <ProfileRoute /> },
      { path: "appearance", element: <AppearanceRoute /> },
      { path: "security", element: <ToProfile /> },
      { path: "sessions", element: <ToProfile /> },
    ],
  },
];
