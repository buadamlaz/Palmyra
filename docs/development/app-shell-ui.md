# App shell visual system

The visual rules of the signed-in shell (`apps/web/src/app/layouts/`) and the page conventions that features rendered inside it follow.

Everything is expressed with Ant Design tokens (`theme.useToken()`) and inline styles. `main.tsx` imports the only global styles: `antd/dist/reset.css`, the bundled `@fontsource` font faces and `app/theme/forms.css` (spacing under form validation messages). The global `ThemeConfig` in `app/theme/appearance.ts` carries the Palmyra palette (`PALMYRA_TOKENS`, light and dark) plus the brand colour; component-level tuning uses a scoped `ConfigProvider` next to the component that needs it.

## Layout

`AppShell.tsx` builds the frame:

- **Desktop (`lg` and up):** a sticky `Layout.Sider` side menu, 240 px wide or 72 px when collapsed. It holds the brand, the navigation and, when expanded, the storage meter (`SiderStorage`: administrators see the server disk, everyone else their own quota). A button in the top bar collapses it; the choice is remembered (`siderPreference.ts`).
- **Smaller screens:** the side menu becomes a `Drawer` opened from a menu button in the top bar (it opens from the right in RTL languages). On phones (below `md`) a bottom tab bar (`navigation/BottomTabs.tsx`) shows the entries marked `bottomBar`; the rest sit behind a "More" drawer.
- **Top bar:** sticky, 64 px high, with the language switcher, the theme toggle and the account menu on the end side.
- **Content:** `Layout.Content` with `paddingXL` inline on desktop and `padding` below `lg`, followed by the footer.

The navigation entries live in `navigation/registry.tsx`: Overview, Files, Shares and Reverse shares for everyone; Settings and Users in the admin section for administrators. The role check there is presentation only; the server checks every request.

Icons are `@tabler/icons-react` components rendered with `aria-hidden`, `focusable="false"` and `1em` size. Any icon passed as a `Menu`/`Dropdown` item `icon` is wrapped in `<span className="anticon">` so Ant Design's icon spacing applies.

## Header controls

- Language: a text button with the language icon; the dropdown lists the instance's supported locales by their own names and saves the choice to the profile.
- Theme: a text button showing a sun or moon for the resolved mode; the dropdown offers light, dark and system and saves the choice to the profile.

## Account menu

- Trigger: an avatar with initials (an uploaded avatar replaces it); on wide screens the name and role sit next to it. The accessible name is always `user.menu.label`.
- The popup (`popupRender`) starts with a non-interactive card holding the name and e-mail; only actions are `menuitem`s: Profile, Appearance, then Sign out (`danger`). Administration pages are reached from the side menu, not from here.

## Footer

`ShellFooter.tsx` shows the version and `Powered by Palmyra`. The version text must stay the bare version string. Each part shows only when the instance enables it; when both are off the footer is not rendered.

## Page conventions

- Every page starts with `AppPageHeader` (`shared/ui/PageHeader`): a breadcrumb that starts at the dashboard, then the icon and the page title as the one `h1`, with the page actions on the far side.
- Do not add page-level padding inside a feature route; the shell provides it.
- Loading states use skeletons shaped like the content that arrives; empty states use icon + title + description + action.

## Settings pages

`settingsRoutes.tsx` mounts `/settings/*` inside `SettingsLayout`, which is only a `<section>` around an `<Outlet>`; each page brings its own header.

- `/settings/profile` holds every personal card on one page: profile, password, two-factor, linked identities, trusted devices and sessions.
- `/settings/appearance` holds theme and accent colour. Changes save on selection; a failed save shows the mapped error and the controls return to the server's value.
- `/settings` opens the profile. `/settings/security` and `/settings/sessions` redirect to the profile and keep their query and hash, because the server sends provider-link results to `/settings/security`.
- Destructive session actions confirm with a `Popconfirm` that states the consequence. Ending the current session is labelled "Sign out", never "Revoke".

## Admin pages

`adminRoutes.tsx` guards `/admin/*` with the full signed-in chain plus `RequireAdmin` and renders `AppShell` + `AdminLayout` (again a bare `<section>` + `<Outlet>`).

- `/admin/users` lists users and invites; the segmented control writes `?view=users|invites`. `/admin/users/:userId` is the user detail page.
- `/admin/settings` is one page of collapsible groups: `general`, `email`, `providers`, `security`, `storage`, `backup`. The address hash opens groups (`#email`, `#general,security`). `/admin/security`, `/admin/smtp` and `/admin/providers` redirect there with the matching hash.
- Server-driven lists keep their state in the URL: `q`, `role`, `status`, `sort`, `cursor`, `limit` (users) and `status`, `cursor`, `limit` (invites). Cursors are opaque; paging uses Next, a trail kept in `location.state` for Previous, and First page. Any filter, sort or page-size change drops the cursor.
- Route loaders only prime the Query cache and never block navigation or throw. They read the cached `/auth/me` and skip priming unless the user is an unrestricted admin, because loaders run before the guard components. Loaders reach the Query client through the router context (`app/router/routeContext.ts`).
- Every admin mutation declares its own invalidation set in `features/admin/api/mutations.ts`. Components never refresh data themselves. A recent-auth challenge (`AUTH_RECENT_AUTH_REQUIRED`) is handled globally and replays the mutation, so success handlers must be safe to run after the replay.
- One-time secrets (temporary password, invite link) are handed to component state from inside `mutationFn`, never returned as mutation data, so they are not kept in the mutation cache. `OneTimeSecretModal` is the only place they are rendered, with an explicit Copy button; closing it drops the value.
- Settings forms save one group each and send only the keys that changed. Nullable settings (`null` = Unlimited / no maximum) are distinct from `0`. The SMTP password is write-only: the field is blank on load, omitted when untouched, sent when typed and `null` only through the explicit Clear action.

## Design integrity

Palmr v3 is the reference for look and behaviour, and a change is made to the
whole app at once: when one card, button row or field changes, every place
with the same pattern changes with it.

- **Action rows sit on the right.** Every card or form action row goes through
  `shared/ui/FormActions`; a note or picker for the left side goes in its
  `start` slot. Dialog footers stay antd's (also on the right).
- **Cards use their full width.** A card with an action row has no `maxWidth`
  wrapper, so its buttons reach the card edge.
- **One password field.** Password inputs are `shared/ui/PasswordInput`
  (Tabler `IconEyeClosed` / `IconEye`), never `Input.Password` directly.
- **One icon per action, taken from v3:** save `IconDeviceFloppy`, create
  `IconPlus`, edit and rename `IconEdit`, delete `IconTrash`, refresh
  `IconRefresh`, upload `IconCloudUpload`, download `IconDownload`, move
  `IconArrowsMove`, profile save `IconUserEdit`, password `IconLock`,
  two-factor `IconShield`.
- **Edit in place like v3.** File names and descriptions use
  `features/files/components/InlineEdit` (pencil on hover, check and cross).

`pnpm --filter web check:structure` runs `scripts/check-web-structure.mjs` and
`scripts/check-web-design.mjs`. The design check enforces the password field,
the retired icons, submit buttons inside `FormActions` and the width rule. A
deliberate exception carries a `design-ok: <reason>` comment on the same or the
previous line.

## Visual validation

Component tests cannot see layout. For any change to the shell, run the real backend against a throwaway data directory and capture desktop (1440 × 900), tablet (834 × 1112) and phone (390 × 844) in both colour schemes, plus the open drawer and the expanded account, language and theme menus.

While iterating, use the Vite dev server with hot reload. It serves the SPA on `http://localhost:5173` and proxies `/api` to the backend (`PALMYRA_DEV_API`, default `http://127.0.0.1:5487`). `PALMYRA_BASE_URL` must be the Vite origin so the backend accepts the browser's requests:

```sh
PALMYRA_DATA_DIR=$(mktemp -d) PALMYRA_BASE_URL=http://localhost:5173 cargo run -p palmyra-server --bin palmyra
pnpm --filter web dev
```

If port 5487 is taken, start the backend with `PALMYRA_PORT=5488` and the web server with `PALMYRA_DEV_API=http://127.0.0.1:5488`. The dev server does not receive the backend's head injection (CSP nonce, favicon), so confirm the final result against the binary serving the built SPA:

```sh
pnpm --filter web build
cargo build -p palmyra-server --bin palmyra --features dev-assets
PALMYRA_DATA_DIR=$(mktemp -d) PALMYRA_PORT=5599 PALMYRA_BASE_URL=http://127.0.0.1:5599 target/debug/palmyra
```

With `dev-assets` the server reads `apps/web/dist` from disk, but the asset manifest is read at startup: restart the binary after each web build.
