# App shell visual system

The visual rules of the authenticated shell (`apps/web/src/app/layouts/`) and the page conventions that features rendered inside it follow. Structure and behavior are defined by FRONTEND_ARCHITECTURE §§3, 12 and M09; this document covers only presentation.

Everything is expressed with Ant Design tokens (`theme.useToken()`) and inline styles. There are no global stylesheets beyond `antd/dist/reset.css` and the bundled `@fontsource` font faces. The global `ThemeConfig` in `app/theme/appearance.ts` carries the Palmyra palette (`PALMYRA_TOKENS`, light and dark) plus the brand colour; component-level tuning uses a scoped `ConfigProvider` next to the component that needs it.

## Layout

The shell follows the Palmr v3 layout: there is no side navigation, drawer or bottom tab bar.

- A sticky top bar, 64 px high, translucent (`color-mix` of `colorBgLayout` at 70 %) with an 8 px `backdrop-filter` blur and a hairline bottom border.
- Inside it, a centred row capped at 1280 px: the brand (logo and instance name, bold, 24 px on desktop and 20 px below `lg`) links to the overview on the start side; the language switcher, the theme toggle and the account menu sit on the end side.
- Page content is centred in the same 1280 px column, `paddingLG` inline on desktop and `padding` below `lg`.
- Icons are `@tabler/icons-react` components rendered with `aria-hidden`, `focusable="false"` and `1em` size. Any icon passed as a `Menu`/`Dropdown` item `icon` is wrapped in `<span className="anticon">` so Ant Design's icon spacing applies.

## Header controls

- Language: a circular text button with the language icon; the dropdown lists the instance's supported locales by their own names and saves the choice to the profile.
- Theme: a circular text button showing a sun or moon for the resolved mode; the dropdown offers light, dark and system and saves the choice to the profile.

## Header account menu

- Trigger: a 36 px avatar with initials on `colorPrimaryBg` in `colorPrimaryText`; an uploaded avatar replaces it. The accessible name is always `user.menu.label`.
- The popup (`popupRender`) prepends a non-interactive card with the name and e-mail; only actions are `menuitem`s. They are Profile, Appearance and Security; administrators also get Administration and Users; Sign out comes last and is `danger`.

## Footer

The version is a small monospace chip (`fontFamilyCode`, `colorFillQuaternary`); its text content must stay the bare version string. `Powered by Palmyra` uses `colorTextTertiary` and stays pinned to the inline end. Both are separated from content by a `colorSplit` hairline. Visibility rules are unchanged (Decision 93).

## Page conventions

- Every route renders exactly one `h1` as its page title: `fontWeight: 700`, `letterSpacing: -0.025em`, `lineHeight: 1.15`, size `clamp(fontSizeHeading3, 2.4vw + 12px, fontSizeHeading1)`.
- Do not add page-level padding or max-width inside a feature route; the shell provides both.
- Loading states use skeletons shaped like the content that arrives; empty states use icon + title + description + action.

## Settings pages

`/settings/*` renders one `h1` ("Settings") from `SettingsLayout`; each section is an `h2` with a one-line secondary description.

- Section navigation is local to the page and never duplicates the primary registry. At `≥ md` it is a 220 px inline `Menu` (selected item `colorFillSecondary`) beside a content column capped at 760 px; below `md` it is a horizontally scrollable row of pill links above the content, so no section is hidden behind an overflow menu.
- Forms keep the vertical layout of the auth screens. Password fields sit in a 480 px column; the language `Select` is capped at 360 px.
- Appearance changes save on selection. The status slot next to the section title reads "Saving…" then "Saved"; a failed save shows the mapped error and the controls return to the server's value.
- Destructive session actions confirm with a `Popconfirm` that states the consequence. Ending the current session is labelled "Sign out", never "Revoke".

## Admin pages

`/admin/*` is guarded by the full authenticated chain plus `RequireAdmin` and renders `AppShell` + `AdminLayout`: one `h1` ("Administration"), a horizontally scrollable row of pill links (Users, Security, SMTP) and one `h2` per page. Users and Invites share `/admin/users`; the segmented control writes `?view=users|invites`.

- Server-driven lists own their state in the URL: `q`, `role`, `status`, `sort`, `cursor`, `limit` (users) and `status`, `cursor`, `limit` (invites). Cursors are opaque; paging uses Next, a trail kept in `location.state` for Previous, and First page. Any filter, sort or page-size change drops the cursor.
- Route loaders only prime the Query cache and never block navigation or throw. They read the cached `/auth/me` and skip priming unless the user is an unrestricted Admin, because loaders run before the guard components. The Query client reaches loaders through the router context (`routeContext.ts`).
- Every Admin mutation declares its own invalidation set in `features/admin/api/mutations.ts`. Components never refresh data themselves and never catch `AUTH_RECENT_AUTH_REQUIRED`: the global challenge replays the mutation, so success handlers are passed to `mutate`/the hook and must be safe to run after the replay.
- One-time secrets (temporary password, invite link) are handed to component state from inside `mutationFn`, never returned as mutation data, so they are not kept in the mutation cache. `OneTimeSecretModal` is the only place they are rendered, with an explicit Copy button; closing it drops the value.
- Settings forms save one group each and send only the keys that changed. Nullable settings (`null` = Unlimited / no maximum) are distinct from `0`. SMTP password is write-only: the field is blank on load, omitted when untouched, sent when typed and `null` only through the explicit Clear action.
- Quota override has three states (`inherit`, `unlimited`, `bytes`). The user detail response does not carry the override mode, so the form infers it from `quotaBytes`, `effectiveQuotaBytes` and the instance default; the mode returned by a save is authoritative.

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

`pnpm check:structure` runs `scripts/check-web-design.mjs`, which enforces the
password field, the retired icons, submit buttons inside `FormActions` and the
width rule. A deliberate exception carries a `design-ok: <reason>` comment on
the same or the previous line.

## Visual validation

Component tests cannot see layout. For any change to the shell, run the real backend against a throwaway data directory and capture desktop (1440 × 900), tablet (834 × 1112) and phone (390 × 844) in both colour schemes, plus the expanded account, language and theme menus.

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
