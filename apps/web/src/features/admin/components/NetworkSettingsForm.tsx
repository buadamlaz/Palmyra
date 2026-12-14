import { IconAlertTriangle, IconDeviceFloppy } from "@tabler/icons-react";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { Alert, Button, Flex, Form, Input, Select, Switch, Tag, theme, Typography } from "antd";
import type { TFunction } from "i18next";
import { useId, useMemo, useState } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import {
  isLoopbackHost,
  isPrivateIpHost,
  isPublicOriginInput,
  normalizeOriginInput,
} from "../../../shared/api/publicOrigin";
import { FormActions } from "../../../shared/ui/FormActions";
import { UserText } from "../../../shared/ui/UserText";
import { qk } from "../../../shared/api/query-keys";
import { isApiErrorCode } from "../../../shared/errors";
import { FormField } from "../../../shared/ui/FormField";
import { useUpdateNetworkSettings } from "../api/mutations";
import type { NetworkPatch, NetworkSettings } from "../types";
import { FeedbackAlerts, SavedStatus, useActionFeedback } from "./ActionFeedback";
import { ConfirmDialog } from "./ConfirmDialog";
import { mapSettingsError } from "./settingsErrors";
import { useSettingsChanges } from "./useSettingsChanges";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

/** The most extra local names; the server enforces the same number. */
export const MAX_LAN_HOSTNAMES = 10;

const PUBLIC_URL_EXAMPLE = "https://files.example.com";
const LAN_HOSTNAME_EXAMPLE = "palmyra.lan";

const DNS_NAME =
  /^(?=.{1,253}$)[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)*$/;

/** A DNS name that is not an IP literal; the server has the final word. */
export function isLanHostname(value: string): boolean {
  return DNS_NAME.test(value) && !/^[\d.]+$/.test(value);
}

/** Suffixes reserved for, or conventionally used on, private networks. */
const LOCAL_SUFFIXES = [".lan", ".local", ".home.arpa", ".internal", ".localhost"] as const;

/**
 * Whether a local name looks like one the owner controls: a single label, a
 * private-network suffix, or a name under the public address's domain. Any
 * other name may belong to someone else, who could then point it at this
 * server and get past the DNS-rebinding guard. Only a hint: split-horizon DNS
 * makes other names legitimate, so the form warns and never blocks.
 */
export function isLocalStyleHostname(name: string, publicHost: string | null): boolean {
  if (!name.includes(".") || LOCAL_SUFFIXES.some((suffix) => name.endsWith(suffix))) {
    return true;
  }
  if (publicHost === null || publicHost === "") {
    return false;
  }
  const labels = publicHost.split(".");
  const domain = labels.length > 2 ? labels.slice(1).join(".") : publicHost;
  return name === domain || name.endsWith(`.${domain}`);
}

function hostOf(url: string): string | null {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return null;
  }
}

/** Lower-case, without a trailing dot or duplicates, in the order typed. */
export function normalizeHostnames(values: readonly string[]): string[] {
  const out: string[] = [];
  for (const raw of values) {
    const value = raw.trim().toLowerCase().replace(/\.$/, "");
    if (value !== "" && !out.includes(value)) {
      out.push(value);
    }
  }
  return out;
}

interface NetworkValues {
  publicUrl: string;
  lanAccessEnabled: boolean;
  lanHostnames: string[];
}

const FIELDS: readonly (keyof NetworkValues)[] = ["publicUrl", "lanAccessEnabled", "lanHostnames"];

function isField(key: string): key is keyof NetworkValues {
  return (FIELDS as readonly string[]).includes(key);
}

function valuesOf(settings: NetworkSettings): NetworkValues {
  return {
    publicUrl: settings.publicUrl ?? "",
    lanAccessEnabled: settings.lanAccessEnabled,
    lanHostnames: [...settings.lanHostnames],
  };
}

function patchOf(current: NetworkSettings, values: NetworkValues): NetworkPatch {
  const patch: NetworkPatch = {};
  if (!current.publicUrlLocked) {
    const typed = normalizeOriginInput(values.publicUrl);
    const publicUrl = typed === "" ? null : typed;
    if (publicUrl !== current.publicUrl) {
      patch.publicUrl = publicUrl;
    }
  }
  if (!current.lanAccessLocked && values.lanAccessEnabled !== current.lanAccessEnabled) {
    patch.lanAccessEnabled = values.lanAccessEnabled;
  }
  // The names are a set: the same names in another order are no change.
  const names = normalizeHostnames(values.lanHostnames);
  if ([...names].sort().join("\n") !== [...current.lanHostnames].sort().join("\n")) {
    patch.lanHostnames = names;
  }
  return patch;
}

function networkSchema(t: TFunction<"admin">, locked: boolean) {
  return z.object({
    publicUrl: z
      .string()
      .refine(
        (value) => locked || normalizeOriginInput(value) === "" || isPublicOriginInput(value),
        { error: t("settings.network.invalidUrl") },
      ),
    lanAccessEnabled: z.boolean(),
    lanHostnames: z
      .array(z.string())
      .refine((names) => normalizeHostnames(names).every(isLanHostname), {
        error: t("settings.errors.invalid"),
      })
      .refine((names) => normalizeHostnames(names).length <= MAX_LAN_HOSTNAMES, {
        error: t("settings.errors.aboveMax", { max: MAX_LAN_HOSTNAMES }),
      }),
  });
}

function originOf(url: string): string | null {
  try {
    return new URL(url).origin;
  } catch {
    return null;
  }
}

interface Risk {
  /** The address this page is open on is the public one (else a local one). */
  onPublic: boolean;
  /** The public address after saving, offered as the way back in. */
  publicUrl: string | null;
}

/**
 * Whether saving would cut off the address this page is open on: one rule
 * for every change (a new public address, local access off, an extra local
 * name removed). The address keeps working when it is the public address
 * after saving, a loopback address, or a local one that local access still
 * accepts.
 */
function riskOf(current: NetworkSettings, patch: NetworkPatch): Risk | null {
  const { origin, hostname } = window.location;
  const publicAfter =
    current.publicUrlLocked || patch.publicUrl === undefined
      ? current.publicUrlLocked
        ? current.effectivePublicUrl
        : current.publicUrl
      : patch.publicUrl;
  const lanOn = current.lanAccessLocked
    ? current.lanAccessEnabled
    : (patch.lanAccessEnabled ?? current.lanAccessEnabled);
  const lanNames = patch.lanHostnames ?? current.lanHostnames;
  const reachable =
    (publicAfter !== null && originOf(publicAfter) === origin) ||
    isLoopbackHost(hostname) ||
    (lanOn && (isPrivateIpHost(hostname) || lanNames.includes(hostname)));
  if (reachable) {
    return null;
  }
  return {
    onPublic: originOf(current.effectivePublicUrl) === origin,
    publicUrl: publicAfter,
  };
}

interface NetworkSettingsFormProps {
  settings: NetworkSettings;
}

export function NetworkSettingsForm({ settings }: NetworkSettingsFormProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const idPrefix = useId();
  const id = (field: string) => `${idPrefix}-${field}`;
  const feedback = useActionFeedback<"saved">();
  const client = useQueryClient();
  const update = useUpdateNetworkSettings();
  const locked = settings.publicUrlLocked;
  const schema = useMemo(() => networkSchema(t, locked), [t, locked]);
  const [confirm, setConfirm] = useState<{ patch: NetworkPatch; risk: Risk } | null>(null);
  const {
    control,
    handleSubmit,
    reset,
    setError,
    setFocus,
    formState: { errors, isDirty },
  } = useForm<NetworkValues>({ resolver: zodResolver(schema), defaultValues: valuesOf(settings) });
  const lanOn = useWatch({ control, name: "lanAccessEnabled" });
  const typedNames = useWatch({ control, name: "lanHostnames" });
  const typedPublicUrl = useWatch({ control, name: "publicUrl" });
  const publicHost = hostOf(
    locked ? settings.effectivePublicUrl : normalizeOriginInput(typedPublicUrl),
  );
  const foreignNames = normalizeHostnames(typedNames).filter(
    (name) => isLanHostname(name) && !isLocalStyleHostname(name, publicHost),
  );

  const changed = useSettingsChanges(control, isDirty, schema, (values) =>
    patchOf(settings, values),
  );

  function send(patch: NetworkPatch) {
    feedback.clear();
    update.mutate(patch, {
      onSuccess: (saved) => {
        reset(valuesOf(saved));
        feedback.succeed("saved");
      },
      onError: (error) => {
        if (isApiErrorCode(error, "PUBLIC_URL_LOCKED")) {
          // The environment took over the public address: show the locked field.
          setError("publicUrl", { type: "server", message: t("settings.network.lockedError") });
          void client.invalidateQueries({ queryKey: qk.admin.settings("network"), exact: true });
          return;
        }
        const failure = mapSettingsError(error, t, FIELDS);
        if (failure === null) {
          return;
        }
        if (failure.kind === "general") {
          feedback.fail(failure.error);
          return;
        }
        if (isField(failure.key)) {
          setError(failure.key, { type: "server", message: failure.message });
          setFocus(failure.key);
        }
      },
    });
  }

  function submit(values: NetworkValues) {
    if (update.isPending) {
      return;
    }
    const patch = patchOf(settings, values);
    if (Object.keys(patch).length === 0) {
      return;
    }
    const risk = riskOf(settings, patch);
    if (risk !== null) {
      setConfirm({ patch, risk });
      return;
    }
    send(patch);
  }

  const pending = update.isPending;
  const configured = locked || settings.publicUrl !== null;
  const hintStyle = { fontSize: token.fontSizeSM };

  return (
    <>
      <form
        noValidate
        aria-busy={pending}
        onSubmit={(event) => {
          void handleSubmit(submit)(event);
        }}
      >
        <Form layout="vertical" component={false} requiredMark={false} disabled={pending}>
          <Flex vertical gap={token.marginXXS}>
            <FeedbackAlerts feedback={feedback} />
            <FormField
              id={id("publicUrl")}
              label={t("settings.network.publicUrl")}
              error={errors.publicUrl?.message}
              extra={
                locked ? t("settings.network.lockedHint") : t("settings.network.publicUrlHint")
              }
            >
              {(control_) =>
                locked ? (
                  <Input {...control_} value={settings.effectivePublicUrl} disabled readOnly />
                ) : (
                  <Controller
                    name="publicUrl"
                    control={control}
                    render={({ field }) => (
                      <Input
                        dir="ltr"
                        {...field}
                        {...control_}
                        type="url"
                        inputMode="url"
                        autoComplete="off"
                        spellCheck={false}
                        placeholder={PUBLIC_URL_EXAMPLE}
                      />
                    )}
                  />
                )
              }
            </FormField>
            {configured && !settings.trustProxyConfigured ? (
              <Alert
                type="info"
                showIcon
                data-testid="network-proxy-hint"
                title={t("settings.network.proxyHint")}
                style={{ marginBottom: token.marginSM }}
              />
            ) : null}
            <Controller
              name="lanAccessEnabled"
              control={control}
              render={({ field }) => (
                <Flex vertical gap={2} style={{ marginBottom: token.marginSM }}>
                  <Flex align="center" gap={token.marginXS}>
                    <Switch
                      id={id("lanAccessEnabled")}
                      checked={field.value}
                      onChange={field.onChange}
                      disabled={pending || settings.lanAccessLocked}
                      aria-describedby={id("lanAccessEnabled-hint")}
                    />
                    <label htmlFor={id("lanAccessEnabled")}>
                      {t("settings.network.lanAccess")}
                    </label>
                  </Flex>
                  <Typography.Text
                    id={id("lanAccessEnabled-hint")}
                    type="secondary"
                    style={hintStyle}
                  >
                    {settings.lanAccessLocked
                      ? t("settings.network.lanLockedHint")
                      : t("settings.network.lanAccessHint")}
                  </Typography.Text>
                </Flex>
              )}
            />
            {lanOn ? (
              <FormField
                id={id("lanHostnames")}
                label={t("settings.network.lanHostnames")}
                error={errors.lanHostnames?.message}
                extra={t("settings.network.lanHostnamesHint")}
              >
                {(control_) => (
                  <Controller
                    name="lanHostnames"
                    control={control}
                    render={({ field }) => (
                      <Select<string[]>
                        {...control_}
                        ref={field.ref}
                        mode="tags"
                        open={false}
                        suffix={null}
                        value={field.value}
                        onChange={(next) => {
                          field.onChange(normalizeHostnames(next));
                        }}
                        onBlur={field.onBlur}
                        tokenSeparators={[",", ";", " ", "\n"]}
                        placeholder={LAN_HOSTNAME_EXAMPLE}
                        tagRender={({ label, value, closable, onClose }) => (
                          <Tag
                            closable={closable}
                            onClose={onClose}
                            color={
                              typeof value === "string" && isLanHostname(value)
                                ? "default"
                                : "error"
                            }
                            style={{ marginInlineEnd: 4 }}
                          >
                            <UserText>{label}</UserText>
                          </Tag>
                        )}
                      />
                    )}
                  />
                )}
              </FormField>
            ) : null}
            {lanOn && foreignNames.length > 0 ? (
              <Alert
                type="warning"
                showIcon
                data-testid="network-foreign-names"
                title={t("settings.network.lanHostnamesForeign", {
                  names: foreignNames.join(", "),
                })}
                style={{ marginBottom: token.marginSM }}
              />
            ) : null}
            <FormActions>
              <SavedStatus feedback={feedback} dirty={changed} noticeKey="settings.saved" />
              <Button
                icon={<IconDeviceFloppy {...ICON} />}
                type="primary"
                htmlType="submit"
                loading={pending}
                disabled={!changed}
              >
                {t("settings.save")}
              </Button>
            </FormActions>
          </Flex>
        </Form>
      </form>
      <ConfirmDialog
        open={confirm !== null}
        title={t("settings.network.confirm.title")}
        icon={IconAlertTriangle}
        description={
          confirm === null
            ? null
            : confirm.risk.onPublic
              ? t("settings.network.confirm.publicBody", { origin: window.location.origin })
              : confirm.risk.publicUrl === null
                ? t("settings.network.confirm.localBodyNoPublic", {
                    origin: window.location.origin,
                  })
                : t("settings.network.confirm.localBody", {
                    origin: window.location.origin,
                    publicUrl: confirm.risk.publicUrl,
                  })
        }
        confirmLabel={t("settings.network.confirm.ok")}
        danger
        onConfirm={() => {
          if (confirm !== null) {
            send(confirm.patch);
          }
          setConfirm(null);
        }}
        onCancel={() => {
          setConfirm(null);
        }}
      />
    </>
  );
}
