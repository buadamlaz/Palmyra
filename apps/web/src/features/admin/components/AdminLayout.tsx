import { Outlet } from "react-router";

/** The frame of the administration pages; each page brings its own v3 header. */
export function AdminLayout() {
  return (
    <section data-testid="admin-page">
      <Outlet />
    </section>
  );
}
