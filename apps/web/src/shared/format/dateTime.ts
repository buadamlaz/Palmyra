const DATE_TIME_OPTIONS: Intl.DateTimeFormatOptions = { dateStyle: "medium", timeStyle: "short" };
const LONG_DATE_TIME_OPTIONS: Intl.DateTimeFormatOptions = {
  dateStyle: "long",
  timeStyle: "medium",
};

/** Each unit and how many of it make the next one, smallest first. */
const RELATIVE_UNITS: readonly (readonly [Intl.RelativeTimeFormatUnit, number])[] = [
  ["second", 60],
  ["minute", 60],
  ["hour", 24],
  ["day", 7],
  ["week", 4.35],
  ["month", 12],
  ["year", Number.POSITIVE_INFINITY],
];

export function formatDateTime(value: string, locale: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  try {
    return new Intl.DateTimeFormat(locale, DATE_TIME_OPTIONS).format(date);
  } catch {
    return date.toISOString();
  }
}

/** A date and time with seconds, for a detail view where the exact moment matters. */
export function formatLongDateTime(value: string, locale: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  try {
    return new Intl.DateTimeFormat(locale, LONG_DATE_TIME_OPTIONS).format(date);
  } catch {
    return date.toISOString();
  }
}

/** How long ago (or ahead) a moment is, in the largest unit that fits: "3 hours ago". */
export function formatRelativeTime(value: string, locale: string, now = Date.now()): string {
  const time = new Date(value).getTime();
  if (Number.isNaN(time)) {
    return value;
  }
  let amount = (time - now) / 1000;
  let unit: Intl.RelativeTimeFormatUnit = "second";
  for (const [step, size] of RELATIVE_UNITS) {
    unit = step;
    if (Math.abs(amount) < size) {
      break;
    }
    amount /= size;
  }
  try {
    return new Intl.RelativeTimeFormat(locale, { numeric: "auto" }).format(
      Math.round(amount),
      unit,
    );
  } catch {
    return new Date(time).toISOString();
  }
}
