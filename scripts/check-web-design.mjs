#!/usr/bin/env node
// Design integrity checks for the web app, see docs/development/app-shell-ui.md
// "Design integrity". Palmr v3 is the
// reference: one way to lay out an action row, one password field, one icon
// per action. A rule that needs an exception says so in the source with a
// `design-ok: <reason>` comment on the same or the previous line.
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const defaultSourceRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../apps/web/src");
const sourceRoot = resolve(process.argv[2] ?? defaultSourceRoot);

/** Icons replaced by Palmr v3's icon for the same action. */
const RETIRED_ICONS = {
  IconPencil: "IconEdit",
  IconFolderSymlink: "IconArrowsMove",
  IconUpload: "IconCloudUpload",
  IconUserOff: "IconBan",
  IconMailForward: "IconLink",
  IconEyeOff: "IconEyeClosed (through shared/ui/PasswordInput)",
};

/**
 * Files whose submit buttons are not a card action row: full-width buttons of
 * the sign-in and public pages, and dialogs whose footer antd places on the right.
 */
const SUBMIT_OUTSIDE_ACTIONS = new Set([
  "features/auth/components/LoginForm.tsx",
  "features/auth/components/ForgotPassword.tsx",
  "features/auth/components/InviteAcceptForm.tsx",
  "features/auth/components/NewPasswordForm.tsx",
  "features/auth/components/SecondFactorForm.tsx",
  "features/auth/components/RecentAuthModal.tsx",
  "features/setup/components/SetupForm.tsx",
  "features/admin/components/CreateUserModal.tsx",
  "features/admin/components/CreateInviteModal.tsx",
  "features/public/routes/PublicSharePage.tsx",
  "features/public/routes/PublicReceivePage.tsx",
]);

function walk(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      return walk(path);
    }
    return /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
  });
}

function lineOf(text, index) {
  return text.slice(0, index).split("\n").length;
}

function waived(lines, line) {
  return [lines[line - 1], lines[line - 2]].some((text) => text?.includes("design-ok:"));
}

const violations = [];
for (const path of walk(sourceRoot)) {
  const file = relative(sourceRoot, path).replaceAll("\\", "/");
  const text = readFileSync(path, "utf8");
  const lines = text.split("\n");
  const report = (index, message) => {
    const line = lineOf(text, index);
    if (!waived(lines, line)) {
      violations.push(`${file}:${String(line)}: ${message}`);
    }
  };

  // 1. One password field: shared/ui/PasswordInput.
  if (file !== "shared/ui/PasswordInput.tsx") {
    for (const match of text.matchAll(/Input\.Password\b/g)) {
      report(match.index, "use shared/ui/PasswordInput instead of Input.Password");
    }
  }

  // 2. Palmr v3's icon for each action.
  for (const [retired, replacement] of Object.entries(RETIRED_ICONS)) {
    for (const match of text.matchAll(new RegExp(`\\b${retired}\\b`, "g"))) {
      report(match.index, `${retired} is retired, use ${replacement}`);
    }
  }

  // 3. A card's submit button sits in its FormActions row, on the right.
  if (!SUBMIT_OUTSIDE_ACTIONS.has(file)) {
    for (const match of text.matchAll(/htmlType="submit"/g)) {
      const before = text.slice(0, match.index);
      const open = (before.match(/<FormActions\b/g) ?? []).length;
      const closed = (before.match(/<\/FormActions>/g) ?? []).length;
      const inModalFooter = /footer=\{[^}]*$/.test(before.slice(-400));
      if (open <= closed && !inModalFooter) {
        report(match.index, "a submit button belongs in <FormActions> (right-aligned row)");
      }
    }
  }

  // 4. Cards with an action row use the card's full width: no width caps.
  if (text.includes("<FormActions")) {
    for (const match of text.matchAll(/\bmaxWidth\s*:/g)) {
      report(match.index, "no maxWidth in a card with an action row (buttons must reach the card edge)");
    }
  }
}

if (violations.length > 0) {
  for (const violation of violations.sort()) {
    console.error(`check-web-design: ${violation}`);
  }
  console.error(
    `check-web-design: ${String(violations.length)} violation(s). Fix them, or mark a ` +
      "deliberate exception with a `design-ok: <reason>` comment.",
  );
  process.exit(1);
}

console.log(`check-web-design: ok (${relative(process.cwd(), sourceRoot) || "."})`);
