import { Outlet } from "react-router";

/** The frame of the personal pages; each page brings its own v3 header. */
export function SettingsLayout() {
  return (
    <section data-testid="settings-page">
      <Outlet />
    </section>
  );
}
