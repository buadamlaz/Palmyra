import { IconCheck, IconEdit, IconX } from "@tabler/icons-react";
import { Button, Flex, Input, type InputRef, theme } from "antd";
import { type ReactNode, useRef, useState } from "react";

const ICON = { "aria-hidden": true, focusable: "false", width: 14, height: 14 } as const;

interface InlineEditProps {
  /** The text being edited. */
  value: string;
  /** What the cell shows while not editing. */
  display: ReactNode;
  editing: boolean;
  onEditingChange: (editing: boolean) => void;
  /** Called with the trimmed text when it differs from the value. */
  onSave: (next: string) => void;
  inputLabel: string;
  editLabel: string;
  saveLabel: string;
  cancelLabel: string;
  maxLength?: number;
  /** An empty text cannot be saved (a name); otherwise it clears the value. */
  required?: boolean;
  /** Selects the name without its extension when editing starts (a file). */
  selectStem?: boolean;
}

/**
 * A text edited in place, as in Palmr v3's file table: a pencil appears when
 * the cell is hovered or focused; the field saves with Enter or the check mark
 * and cancels with Escape or the cross.
 */
export function InlineEdit({
  value,
  display,
  editing,
  onEditingChange,
  onSave,
  inputLabel,
  editLabel,
  saveLabel,
  cancelLabel,
  maxLength,
  required = false,
  selectStem = false,
}: InlineEditProps) {
  const { token } = theme.useToken();
  const [draft, setDraft] = useState(value);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const focusedOnce = useRef(false);

  const start = () => {
    setDraft(value);
    focusedOnce.current = false;
    onEditingChange(true);
  };
  const cancel = () => {
    onEditingChange(false);
  };
  const save = () => {
    const next = draft.trim();
    if (required && next.length === 0) {
      return;
    }
    onEditingChange(false);
    if (next !== value) {
      onSave(next);
    }
  };
  const focusField = (input: InputRef | null) => {
    if (input === null || focusedOnce.current) {
      return;
    }
    focusedOnce.current = true;
    input.focus();
    const dot = value.lastIndexOf(".");
    const end = selectStem && dot > 0 ? dot : value.length;
    input.input?.setSelectionRange(0, end);
  };

  if (editing) {
    return (
      <Flex
        align="center"
        gap={token.marginXXS}
        style={{ minWidth: 0 }}
        onClick={(event) => {
          event.stopPropagation();
        }}
        onDoubleClick={(event) => {
          event.stopPropagation();
        }}
      >
        <Input
          size="small"
          value={draft}
          {...(maxLength === undefined ? {} : { maxLength })}
          aria-label={inputLabel}
          ref={focusField}
          status={required && draft.trim().length === 0 ? "error" : ""}
          style={{ minWidth: 120 }}
          onChange={(event) => {
            setDraft(event.target.value);
          }}
          onPressEnter={save}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              cancel();
            }
          }}
        />
        <Button
          type="text"
          size="small"
          icon={<IconCheck {...ICON} />}
          aria-label={saveLabel}
          title={saveLabel}
          style={{ color: token.colorSuccess, flex: "none" }}
          onClick={save}
        />
        <Button
          type="text"
          size="small"
          icon={<IconX {...ICON} />}
          aria-label={cancelLabel}
          title={cancelLabel}
          style={{ color: token.colorError, flex: "none" }}
          onClick={cancel}
        />
      </Flex>
    );
  }

  return (
    <Flex
      align="center"
      gap={token.marginXXS}
      style={{ minWidth: 0 }}
      onMouseEnter={() => {
        setHovered(true);
      }}
      onMouseLeave={() => {
        setHovered(false);
      }}
    >
      <div style={{ minWidth: 0 }}>{display}</div>
      <Button
        type="text"
        size="small"
        icon={<IconEdit {...ICON} />}
        aria-label={editLabel}
        title={editLabel}
        style={{
          color: token.colorTextTertiary,
          flex: "none",
          opacity: hovered || focused ? 1 : 0,
          transition: `opacity ${token.motionDurationFast}`,
        }}
        onFocus={() => {
          setFocused(true);
        }}
        onBlur={() => {
          setFocused(false);
        }}
        onClick={(event) => {
          event.stopPropagation();
          start();
        }}
      />
    </Flex>
  );
}
