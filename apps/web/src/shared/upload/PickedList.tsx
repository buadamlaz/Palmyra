import { IconFolder, IconX } from "@tabler/icons-react";
import { Button, Flex, theme, Typography } from "antd";
import { useTranslation } from "react-i18next";
import { formatBytes } from "../format/bytes";
import { FileTypeIcon } from "../ui/FileTypeIcon";
import { UserText } from "../ui/UserText";
import { groupPicked } from "./pick";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** One picked file waiting to be sent, with the reason it cannot be, if any. */
export interface ListedPick {
  readonly key: string;
  readonly file: File;
  readonly relativePath: string;
  readonly problem: string | null;
}

export interface PickedListProps {
  items: readonly ListedPick[];
  /** Removes the given picks (one file, or every file of a folder). */
  onRemove: (keys: readonly string[]) => void;
  onClear: () => void;
  /** The list scrolls past this height, so the page never grows with the selection. */
  maxHeight?: number;
}

function totalOf(items: readonly ListedPick[]): number {
  return items.reduce((sum, item) => sum + item.file.size, 0);
}

/**
 * The files chosen for an upload before it starts: a header with the count,
 * size and "Remove all", then one row per file or per chosen folder, in a
 * box that scrolls instead of stretching the page.
 */
export function PickedList({ items, onRemove, onClear, maxHeight = 264 }: PickedListProps) {
  const { t, i18n } = useTranslation("common");
  const { token } = theme.useToken();
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  const groups = groupPicked(
    items,
    (item) => item.relativePath,
    (item) => item.key,
  );
  const line = `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`;

  return (
    <div
      data-testid="picked-list"
      style={{ border: line, borderRadius: token.borderRadiusLG, overflow: "hidden" }}
    >
      <Flex
        align="center"
        justify="space-between"
        gap={token.marginSM}
        style={{
          padding: `${String(token.paddingXXS)}px ${String(token.paddingXS)}px ${String(token.paddingXXS)}px ${String(token.padding)}px`,
          background: token.colorFillQuaternary,
          borderBottom: line,
        }}
      >
        <Flex align="baseline" gap={token.marginXS} wrap style={{ minWidth: 0 }}>
          <Typography.Text
            strong
            style={{ fontSize: token.fontSizeSM, textTransform: "uppercase", letterSpacing: 0.4 }}
          >
            {t("picker.title")}
          </Typography.Text>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            {t("picker.summary", {
              n: items.length,
              count: items.length,
              size: size(totalOf(items)),
            })}
          </Typography.Text>
        </Flex>
        <Button type="text" size="small" icon={<IconX {...ICON} />} onClick={onClear}>
          {t("picker.clear")}
        </Button>
      </Flex>
      <div style={{ maxHeight, overflowY: "auto", marginBottom: -1 }}>
        {groups.map((group) => {
          const folder = group.kind === "folder";
          const name = folder ? group.name : group.item.file.name;
          const members = folder ? group.items : [group.item];
          const problems = members.filter((item) => item.problem !== null);
          const detail = folder
            ? t("picker.summary", {
                n: members.length,
                count: members.length,
                size: size(totalOf(members)),
              })
            : (group.item.problem ?? size(group.item.file.size));
          const danger = folder ? false : group.item.problem !== null;
          return (
            <Flex
              key={group.key}
              align="center"
              gap={token.marginSM}
              data-testid="picked-row"
              data-kind={group.kind}
              style={{
                padding: `${String(token.paddingXS)}px ${String(token.padding)}px`,
                borderBottom: line,
              }}
            >
              {folder ? (
                <span
                  aria-hidden="true"
                  style={{
                    display: "inline-grid",
                    placeItems: "center",
                    flex: "none",
                    width: 28,
                    height: 28,
                    borderRadius: token.borderRadius,
                    background: token.colorPrimaryBg,
                    color: token.colorPrimary,
                  }}
                >
                  <IconFolder width={18} height={18} />
                </span>
              ) : (
                <FileTypeIcon
                  contentType={
                    group.item.file.type === "" ? "application/octet-stream" : group.item.file.type
                  }
                  size={28}
                />
              )}
              <Flex vertical style={{ flex: 1, minWidth: 0 }}>
                <Typography.Text ellipsis>
                  <UserText>{name}</UserText>
                </Typography.Text>
                <Typography.Text
                  type={danger ? "danger" : "secondary"}
                  style={{ fontSize: token.fontSizeSM }}
                >
                  {detail}
                </Typography.Text>
                {folder && problems.length > 0 ? (
                  <Typography.Text type="danger" style={{ fontSize: token.fontSizeSM }}>
                    {t("picker.problems", { n: problems.length, count: problems.length })}
                  </Typography.Text>
                ) : null}
              </Flex>
              <Button
                type="text"
                size="small"
                icon={<IconX {...ICON} />}
                aria-label={
                  folder ? t("picker.removeFolder", { name }) : t("picker.remove", { name })
                }
                onClick={() => {
                  onRemove(members.map((item) => item.key));
                }}
              />
            </Flex>
          );
        })}
      </div>
    </div>
  );
}
