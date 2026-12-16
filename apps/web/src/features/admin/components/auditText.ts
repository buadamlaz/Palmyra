import { useTranslation } from "react-i18next";
import { type AuditEvent, isAuditAction, isAuditTarget } from "../types";

/**
 * The words the audit log shows for an event's codes. An action or target
 * this build does not know yet (a newer server) shows its code, never a
 * missing translation key.
 */
export function useAuditText() {
  const { t } = useTranslation("admin");
  return {
    action: (code: string) => (isAuditAction(code) ? t(`audit.actions.${code}`) : code),
    target: (type: string) => (isAuditTarget(type) ? t(`audit.targets.${type}`) : type),
    /** The acting account's username, else the recorded label, else the kind of actor. */
    actor: (event: AuditEvent) =>
      event.actorUsername ?? event.actorLabel ?? t(`audit.actors.${event.actorType}`),
  };
}
