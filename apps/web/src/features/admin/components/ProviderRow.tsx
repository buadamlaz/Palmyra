import {
  IconBrandAuth0,
  IconBrandDiscord,
  IconBrandGithub,
  IconBrandGoogle,
  IconChevronDown,
  IconChevronUp,
  IconDots,
  IconEdit,
  IconGripVertical,
  IconKey,
  IconPlugConnected,
  IconShieldLock,
  IconTrash,
} from "@tabler/icons-react";
import { Button, Dropdown, Flex, Switch, theme, Tooltip, Typography } from "antd";
import { type DragEventHandler, type KeyboardEvent, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatDateTime } from "../../../shared/format/dateTime";
import type { Provider } from "../types";
import { ProviderChecks, type CheckLine } from "./ProviderChecks";
import { parseValidationError } from "./providerFormModel";
import { RedirectUri } from "./RedirectUri";
import { UserText } from "../../../shared/ui/UserText";

export interface ProviderDragProps {
  dragging: boolean;
  over: boolean;
  onDragStart: DragEventHandler<HTMLElement>;
  onDragOver: DragEventHandler<HTMLElement>;
  onDrop: DragEventHandler<HTMLElement>;
  onDragEnd: DragEventHandler<HTMLElement>;
}

interface ProviderRowProps {
  provider: Provider;
  position: number;
  total: number;
  busy: boolean;
  testing: boolean;
  checks: readonly CheckLine[] | null;
  /** Just added: scrolled into view and shows the redirect URI to copy. */
  justCreated?: boolean;
  drag: ProviderDragProps;
  onEdit: (provider: Provider) => void;
  onTest: (provider: Provider) => void;
  onDelete: (provider: Provider) => void;
  onToggle: (provider: Provider, enabled: boolean) => void;
  onMove: (provider: Provider, delta: -1 | 1) => void;
}

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

export function PresetIcon({ preset }: { preset: Provider["preset"] }) {
  switch (preset) {
    case "google":
      return <IconBrandGoogle {...ICON} />;
    case "github":
      return <IconBrandGithub {...ICON} />;
    case "discord":
      return <IconBrandDiscord {...ICON} />;
    case "auth0":
      return <IconBrandAuth0 {...ICON} />;
    case "generic":
      return <IconShieldLock {...ICON} />;
    default:
      return <IconKey {...ICON} />;
  }
}

function ValidationText({ provider }: { provider: Provider }) {
  const { t, i18n } = useTranslation("admin");
  const { token } = theme.useToken();
  if (provider.validatedAt !== null && provider.validationError === null) {
    return (
      <span
        data-testid="provider-validation"
        data-state="validated"
        style={{ color: token.colorSuccess }}
      >
        {t("providers.row.validation.validated", {
          date: formatDateTime(provider.validatedAt, i18n.language),
        })}
      </span>
    );
  }
  if (provider.validationError !== null) {
    return (
      <span
        data-testid="provider-validation"
        data-state="failed"
        style={{ color: token.colorError }}
      >
        {t("providers.row.validation.failed")}
      </span>
    );
  }
  return (
    <span data-testid="provider-validation" data-state="untested">
      {t("providers.row.validation.untested")}
    </span>
  );
}

/**
 * One provider as in Palmr v3: a drag handle, the name with its state, and on
 * the right the switch and the edit pencil. Testing, moving by keyboard and
 * deleting sit in the row's menu.
 */
export function ProviderRow({
  provider,
  position,
  total,
  busy,
  testing,
  checks,
  justCreated = false,
  drag,
  onEdit,
  onTest,
  onDelete,
  onToggle,
  onMove,
}: ProviderRowProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const persistedFailures = parseValidationError(provider.validationError);
  const shownChecks: readonly CheckLine[] | null =
    checks ??
    (persistedFailures.length === 0
      ? null
      : persistedFailures.map((failure) => ({
          name: failure.name,
          ok: false,
          detail: failure.reason,
        })));
  const name = provider.displayName;
  const row = useRef<HTMLLIElement>(null);
  useEffect(() => {
    const element = row.current;
    if (justCreated && element !== null && typeof element.scrollIntoView === "function") {
      element.scrollIntoView({ block: "center" });
    }
  }, [justCreated]);

  function onHandleKey(event: KeyboardEvent<HTMLElement>) {
    if (busy) {
      return;
    }
    if (event.key === "ArrowUp" && position > 1) {
      event.preventDefault();
      onMove(provider, -1);
    } else if (event.key === "ArrowDown" && position < total) {
      event.preventDefault();
      onMove(provider, 1);
    }
  }

  return (
    <li
      ref={row}
      data-testid="provider-row"
      data-provider-id={provider.id}
      data-provider-slug={provider.slug}
      data-dragging={drag.dragging ? "true" : "false"}
      onDragOver={drag.onDragOver}
      onDrop={drag.onDrop}
      style={{
        listStyle: "none",
        padding: `${String(token.paddingSM)}px ${String(token.padding)}px`,
        marginBottom: token.marginXS,
        border: `${String(token.lineWidth)}px ${token.lineType} ${
          drag.over ? token.colorPrimary : token.colorBorderSecondary
        }`,
        borderRadius: token.borderRadiusLG,
        background: token.colorBgContainer,
        opacity: drag.dragging ? 0.55 : 1,
      }}
    >
      <Flex align="center" gap={token.marginSM}>
        <Tooltip title={t("providers.row.drag")}>
          <span
            role="button"
            tabIndex={0}
            aria-label={t("providers.row.drag")}
            data-testid="provider-drag-handle"
            draggable={!busy}
            onDragStart={drag.onDragStart}
            onDragEnd={drag.onDragEnd}
            onKeyDown={onHandleKey}
            style={{
              cursor: busy ? "default" : "grab",
              fontSize: 18,
              color: token.colorTextTertiary,
              lineHeight: 1,
              display: "inline-flex",
              flex: "none",
            }}
          >
            <IconGripVertical {...ICON} />
          </span>
        </Tooltip>
        <span style={{ fontSize: 22, lineHeight: 1, display: "inline-flex", flex: "none" }}>
          <PresetIcon preset={provider.preset} />
        </span>
        <Flex vertical gap={2} style={{ flex: 1, minWidth: 0 }}>
          <Flex align="center" gap={token.marginXS} style={{ minWidth: 0 }}>
            <span
              data-testid="provider-enabled"
              data-enabled={provider.enabled ? "true" : "false"}
              title={t(provider.enabled ? "providers.row.enabled" : "providers.row.disabled")}
              style={{
                width: 8,
                height: 8,
                borderRadius: "50%",
                flex: "none",
                background: provider.enabled ? token.colorSuccess : token.colorTextQuaternary,
              }}
            />
            <Typography.Text strong ellipsis>
              <UserText>{name}</UserText>
            </Typography.Text>
          </Flex>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            <span>{t(`providers.row.protocol.${provider.protocol}`)}</span>
            {" · "}
            <span>{provider.slug}</span>
            {" · "}
            <ValidationText provider={provider} />
          </Typography.Text>
        </Flex>
        <Switch
          checked={provider.enabled}
          disabled={busy}
          aria-label={t("providers.row.toggle", { name })}
          onChange={(checked) => {
            onToggle(provider, checked);
          }}
        />
        <Tooltip title={t("providers.row.edit")}>
          <Button
            type="text"
            disabled={busy}
            aria-label={t("providers.row.editLabel", { name })}
            icon={<IconEdit {...ICON} />}
            onClick={() => {
              onEdit(provider);
            }}
          />
        </Tooltip>
        <Dropdown
          trigger={["click"]}
          disabled={busy}
          menu={{
            items: [
              {
                key: "test",
                icon: <IconPlugConnected {...ICON} />,
                label: t("providers.row.testLabel", { name }),
                disabled: testing,
                onClick: () => {
                  onTest(provider);
                },
              },
              {
                key: "up",
                icon: <IconChevronUp {...ICON} />,
                label: t("providers.row.moveUp", { name }),
                disabled: position === 1,
                onClick: () => {
                  onMove(provider, -1);
                },
              },
              {
                key: "down",
                icon: <IconChevronDown {...ICON} />,
                label: t("providers.row.moveDown", { name }),
                disabled: position === total,
                onClick: () => {
                  onMove(provider, 1);
                },
              },
              { type: "divider" },
              {
                key: "delete",
                icon: <IconTrash {...ICON} />,
                danger: true,
                label: t("providers.row.deleteLabel", { name }),
                onClick: () => {
                  onDelete(provider);
                },
              },
            ],
          }}
        >
          <Button
            type="text"
            loading={testing}
            disabled={busy}
            aria-label={t("providers.row.more", { name })}
            icon={<IconDots {...ICON} />}
          />
        </Dropdown>
      </Flex>
      {shownChecks === null ? null : (
        <div style={{ marginTop: token.marginSM, paddingInlineStart: 56 }}>
          <ProviderChecks checks={shownChecks} label={t("providers.checks.title", { name })} />
        </div>
      )}
      {justCreated ? (
        <div style={{ marginTop: token.marginSM, paddingInlineStart: 56 }}>
          <RedirectUri value={provider.redirectUri} />
        </div>
      ) : null}
    </li>
  );
}
