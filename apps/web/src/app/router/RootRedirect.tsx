import { Navigate, useNavigate } from "react-router";
import { HomePage } from "../../features/public";
import type { BootState } from "../bootstrap/bootState";
import { useBootState } from "../bootstrap/bootState";
import { AppBrand } from "../layouts/AppBrand";
import { PublicLayout } from "../layouts/PublicLayout";
import { PATHS } from "./paths";

/**
 * Where `/` leads: setup until it is done, the dashboard for a signed-in
 * user, else the public home page (`null`) when the administrator shows it,
 * or the sign-in page.
 */
export function rootDestination({ bootstrap, me }: BootState): string | null {
  if (!bootstrap.setupCompleted) {
    return PATHS.setup;
  }
  if (me !== null) {
    return PATHS.overview;
  }
  return bootstrap.homePageEnabled ? null : PATHS.login;
}

export function RootRedirect() {
  const state = useBootState();
  const navigate = useNavigate();
  const destination = rootDestination(state);
  if (destination !== null) {
    return <Navigate to={destination} replace />;
  }
  return (
    <PublicLayout>
      <HomePage
        brand={
          <AppBrand
            appName={state.bootstrap.appName}
            logoUrl={state.bootstrap.logoUrl}
            logoSize={64}
            nameFontSize={44}
            testId="home-brand"
            style={{ justifyContent: "center" }}
          />
        }
        onSignIn={() => {
          void navigate(PATHS.login);
        }}
      />
    </PublicLayout>
  );
}
