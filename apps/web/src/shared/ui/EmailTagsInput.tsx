import { Select, Tag } from "antd";

/** The most addresses one link takes; the server enforces the same number. */
export const MAX_LINK_RECIPIENTS = 20;

// A practical check; the server has the final word.
const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export function isEmail(value: string): boolean {
  return value.length <= 254 && EMAIL.test(value);
}

/** Trimmed and without duplicates (case ignored), in the order typed. */
export function normalizeEmails(values: readonly string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of values) {
    const value = raw.trim();
    const key = value.toLowerCase();
    if (value !== "" && !seen.has(key)) {
      seen.add(key);
      out.push(value);
    }
  }
  return out;
}

/** A form rule: every address valid and no more than the link limit. */
export function emailListRule(messages: { invalid: string; tooMany: string }) {
  return {
    validator: async (_rule: unknown, value: string[] | undefined) => {
      await Promise.resolve();
      const list = value ?? [];
      if (list.some((item) => !isEmail(item))) {
        throw new Error(messages.invalid);
      }
      if (list.length > MAX_LINK_RECIPIENTS) {
        throw new Error(messages.tooMany);
      }
    },
  };
}

/**
 * Email addresses as tags: typed, pasted, or split by commas, semicolons,
 * spaces or new lines. Invalid ones are shown in red.
 */
export function EmailTagsInput({
  value,
  onChange,
  placeholder,
  disabled = false,
  ariaLabel,
  id,
}: {
  value?: string[];
  onChange?: (value: string[]) => void;
  placeholder?: string;
  disabled?: boolean;
  ariaLabel: string;
  id?: string;
}) {
  return (
    <Select<string[]>
      {...(id === undefined ? {} : { id })}
      {...(placeholder === undefined ? {} : { placeholder })}
      mode="tags"
      open={false}
      suffix={null}
      value={value ?? []}
      onChange={(next) => {
        onChange?.(normalizeEmails(next));
      }}
      tokenSeparators={[",", ";", " ", "\n"]}
      disabled={disabled}
      aria-label={ariaLabel}
      style={{ width: "100%" }}
      tagRender={({ label, value: tag, closable, onClose }) => (
        <Tag
          closable={closable}
          onClose={onClose}
          color={typeof tag === "string" && isEmail(tag) ? "default" : "error"}
          style={{ marginInlineEnd: 4 }}
        >
          {label}
        </Tag>
      )}
    />
  );
}
