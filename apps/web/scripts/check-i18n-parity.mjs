#!/usr/bin/env node
import { readdirSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { FALLBACK_LOCALE, NAMESPACES, SUPPORTED_LOCALES } from "../src/app/i18n/catalog.ts";
import {
  DEFAULT_LOCALES_ROOT,
  flattenKeys,
  isPlainObject,
  readNamespace,
} from "./i18n-catalog.mjs";

const localesRoot = resolve(process.argv[2] ?? DEFAULT_LOCALES_ROOT);
const expectedFiles = new Set(NAMESPACES.map((namespace) => `${namespace}.json`));
const problems = [];

function entriesOf(directory) {
  try {
    return readdirSync(directory, { withFileTypes: true });
  } catch (error) {
    console.error(`check-i18n-parity: cannot read ${directory}: ${error.message}`);
    process.exit(2);
  }
}

function loadKeys(locale, namespace) {
  const path = join(localesRoot, locale, `${namespace}.json`);
  let tree;
  try {
    tree = readNamespace(path);
  } catch (error) {
    problems.push(`${locale}/${namespace}.json: unreadable JSON (${error.message})`);
    return null;
  }
  if (!isPlainObject(tree)) {
    problems.push(`${locale}/${namespace}.json: top level must be an object`);
    return null;
  }
  const keys = flattenKeys(tree);
  for (const [key, value] of keys) {
    if (typeof value !== "string") {
      problems.push(`${locale}/${namespace}.json: "${key}" must be a string`);
    }
  }
  return new Set(keys.keys());
}

const localeDirectories = new Set();
for (const entry of entriesOf(localesRoot)) {
  if (!entry.isDirectory() || !SUPPORTED_LOCALES.includes(entry.name)) {
    problems.push(
      `${entry.name}: unexpected entry; only the ${SUPPORTED_LOCALES.length} product locales belong here`,
    );
  } else {
    localeDirectories.add(entry.name);
  }
}

const present = new Map();
for (const locale of SUPPORTED_LOCALES) {
  if (!localeDirectories.has(locale)) {
    problems.push(`${locale}: missing locale directory`);
    continue;
  }
  const files = new Set();
  for (const entry of entriesOf(join(localesRoot, locale))) {
    if (entry.isFile() && expectedFiles.has(entry.name)) {
      files.add(entry.name);
    } else {
      problems.push(`${locale}/${entry.name}: unexpected namespace file`);
    }
  }
  for (const namespace of NAMESPACES) {
    if (!files.has(`${namespace}.json`)) {
      problems.push(`${locale}/${namespace}.json: missing namespace file`);
    } else {
      present.set(`${locale}/${namespace}`, loadKeys(locale, namespace));
    }
  }
}

// Plural keys follow i18next's `key_<category>` suffixes. They are compared
// by their base key, and every locale must carry exactly the categories that
// Intl.PluralRules reports for it (at least `other`).
const PLURAL_SUFFIX = /_(zero|one|two|few|many|other)$/;
const CATEGORY_ORDER = ["zero", "one", "two", "few", "many", "other"];

function pluralCategories(locale) {
  const categories = new Set(new Intl.PluralRules(locale).resolvedOptions().pluralCategories);
  categories.add("other");
  return CATEGORY_ORDER.filter((category) => categories.has(category));
}

function groupKeys(keys) {
  const plain = new Set();
  const plural = new Map();
  for (const key of keys) {
    const match = PLURAL_SUFFIX.exec(key);
    if (match) {
      const base = key.slice(0, match.index);
      if (!plural.has(base)) {
        plural.set(base, new Set());
      }
      plural.get(base).add(match[1]);
    } else {
      plain.add(key);
    }
  }
  return { plain, plural };
}

function describe(categories) {
  return `[${CATEGORY_ORDER.filter((category) => categories.has(category)).join(", ")}]`;
}

let canonicalKeyCount = 0;
for (const namespace of NAMESPACES) {
  const canonicalKeys = present.get(`${FALLBACK_LOCALE}/${namespace}`);
  if (!canonicalKeys) {
    continue;
  }
  const canonical = groupKeys(canonicalKeys);
  canonicalKeyCount += canonical.plain.size + canonical.plural.size;
  for (const locale of SUPPORTED_LOCALES) {
    const keys = present.get(`${locale}/${namespace}`);
    if (!keys) {
      continue;
    }
    const own = groupKeys(keys);
    const expected = pluralCategories(locale);
    for (const [base, categories] of own.plural) {
      if (own.plain.has(base)) {
        problems.push(
          `${locale}/${namespace}.json: "${base}" is both a plain key and a plural key`,
        );
      }
      const wrong =
        categories.size !== expected.length ||
        expected.some((category) => !categories.has(category));
      if (wrong) {
        problems.push(
          `${locale}/${namespace}.json: plural key "${base}" has forms ${describe(categories)}, ` +
            `expected [${expected.join(", ")}]`,
        );
      }
    }
    if (locale === FALLBACK_LOCALE) {
      continue;
    }
    for (const key of canonical.plain) {
      if (!own.plain.has(key)) {
        problems.push(`${locale}/${namespace}.json: missing key "${key}"`);
      }
    }
    for (const base of canonical.plural.keys()) {
      if (!own.plural.has(base)) {
        problems.push(`${locale}/${namespace}.json: missing plural key "${base}"`);
      }
    }
    for (const key of own.plain) {
      if (!canonical.plain.has(key)) {
        problems.push(
          `${locale}/${namespace}.json: orphan key "${key}" (not in ${FALLBACK_LOCALE})`,
        );
      }
    }
    for (const base of own.plural.keys()) {
      if (!canonical.plural.has(base)) {
        problems.push(
          `${locale}/${namespace}.json: orphan plural key "${base}" (not in ${FALLBACK_LOCALE})`,
        );
      }
    }
  }
}

if (problems.length > 0) {
  for (const problem of problems) {
    console.error(`check-i18n-parity: ${problem}`);
  }
  console.error(
    `check-i18n-parity: ${problems.length} problem(s) (FRONTEND_ARCHITECTURE §12.4, G4)`,
  );
  process.exit(1);
}

console.log(
  `check-i18n-parity: ok (${SUPPORTED_LOCALES.length} locales × ${NAMESPACES.length} namespaces, ` +
    `${canonicalKeyCount} keys, ${relative(process.cwd(), localesRoot) || "."})`,
);
