import type { components } from "../../shared/api/schema";

type Schemas = components["schemas"];

export type UserRow = Schemas["AdminUserItem"];
export type UserDetail = Schemas["AdminUserDetail"];
export type UserDeletionImpact = Schemas["UserDeletionImpact"];
export type UserSession = Schemas["SessionItem"];
export type IdentityLink = Schemas["AdminIdentityLink"];
export type CreateUserRequest = Schemas["CreateUserRequest"];
export type UpdateUserRequest = Schemas["UpdateUserRequest"];
export type QuotaOverrideRequest = Schemas["QuotaOverrideRequest"];
export type PasswordReset = Schemas["AdminPasswordReset"];

export type InviteItem = Schemas["InviteItem"];
export type InvitePage = Schemas["Page_InviteItem"];
export type InviteStatus = Schemas["InviteStatus"];
export type CreateInviteRequest = Schemas["CreateInviteRequest"];
export type CreatedInvite = Schemas["CreateInviteResponse"];

export type GeneralSettings = Schemas["GeneralSettings"];
export type GeneralPatch = Schemas["GeneralPatch"];
export type SecuritySettings = Schemas["SecuritySettings"];
export type SecurityPatch = Schemas["SecurityPatch"];
export type QuotaSettings = Schemas["QuotaSettings"];
export type QuotaPatch = Schemas["QuotaPatch"];
export type PublicLinkSettings = Schemas["PublicLinkSettings"];
export type PublicLinkPatch = Schemas["PublicLinkPatch"];
export type SmtpSettings = Schemas["SmtpSettings"];
export type SmtpPatch = Schemas["SmtpPatch"];
export type NetworkSettings = Schemas["NetworkSettings"];
export type NetworkPatch = Schemas["NetworkPatch"];
export type SeoSettings = Schemas["SeoSettings"];
export type SeoPatch = Schemas["SeoPatch"];
export type CaptchaSettings = Schemas["CaptchaSettings"];
export type CaptchaPatch = Schemas["CaptchaPatch"];
export type CaptchaChoice = Schemas["CaptchaChoice"];
export type SmtpSecurity = Schemas["SmtpSecurity"];
export type SmtpTestRequest = Schemas["SmtpTestRequest"];
export type SmtpTestResult = Schemas["SmtpTestResult"];
export type SmtpTestStage = Schemas["SmtpTestStage"];
export type SmtpUnsavedSettings = Schemas["SmtpUnsavedSettings"];

export type AuditEvent = Schemas["AuditEventItem"];
export type AuditGroup = Schemas["AuditGroup"];
export type AuditResult = Schemas["AuditResult"];

export type Provider = Schemas["ProviderItem"];
export type ProviderPage = Schemas["Page_ProviderItem"];
export type ProviderPreset = Schemas["PresetItem"];
export type PresetKey = Schemas["Preset"];
export type ProviderProtocol = Schemas["Protocol"];
export type TokenAuthMethod = Schemas["TokenAuthMethod"];
export type CreateProviderRequest = Schemas["CreateProviderRequest"];
export type UpdateProviderRequest = Schemas["UpdateProviderRequest"];
export type DiscoveredProvider = Schemas["Discovered"];
export type ProviderTestResult = Schemas["ProviderTestResult"];
export type PasswordLoginState = Schemas["PasswordLoginState"];
export type PasswordLoginRequest = Schemas["PasswordLoginRequest"];

export const TOKEN_AUTH_METHODS = [
  "client_secret_basic",
  "client_secret_post",
  "none",
] as const satisfies readonly TokenAuthMethod[];

export const USER_ROLES = ["user", "admin"] as const;
export type UserRole = (typeof USER_ROLES)[number];

export const USER_STATUSES = ["active", "inactive"] as const;
export type UserStatus = (typeof USER_STATUSES)[number];

export const USER_SORTS = [
  "createdAt:desc",
  "createdAt:asc",
  "username:asc",
  "username:desc",
  "email:asc",
  "email:desc",
  "usedBytes:desc",
  "usedBytes:asc",
] as const;
export type UserSort = (typeof USER_SORTS)[number];

export const INVITE_STATUSES = [
  "pending",
  "accepted",
  "revoked",
  "expired",
] as const satisfies readonly InviteStatus[];

export const AUDIT_GROUPS = [
  "security",
  "users",
  "files",
  "shares",
  "receiveLinks",
  "system",
] as const satisfies readonly AuditGroup[];

export const AUDIT_RESULTS = [
  "success",
  "failure",
  "denied",
] as const satisfies readonly AuditResult[];

/** Every action code the server records; each has a label under `audit.actions`. */
export const AUDIT_ACTIONS = [
  "JOB_DEAD_LETTERED",
  "SETTING_CHANGED",
  "SMTP_SETTINGS_CHANGED",
  "SECURITY_POLICY_CHANGED",
  "MANDATORY_2FA_POLICY_CHANGED",
  "STORAGE_ORPHAN_DETECTED",
  "QUOTA_DRIFT_DETECTED",
  "SESSION_REVOKED",
  "ALL_SESSIONS_REVOKED",
  "TRUSTED_DEVICE_REVOKED",
  "SETUP_COMPLETED",
  "USER_CREATED",
  "USER_ROLE_CHANGED",
  "USER_ACTIVATED",
  "USER_DEACTIVATED",
  "USER_DELETED",
  "USER_EMAIL_CHANGE_REQUESTED",
  "USER_EMAIL_CHANGE_CONFIRMED",
  "USER_PASSWORD_RESET_BY_ADMIN",
  "QUOTA_OVERRIDE_CHANGED",
  "INVITE_CREATED",
  "INVITE_REVOKED",
  "INVITE_CONSUMED",
  "LOGIN_SUCCEEDED",
  "LOGIN_FAILED",
  "LOGIN_LOCKED_OUT",
  "LOGOUT",
  "PASSWORD_CHANGED",
  "PASSWORD_RESET_COMPLETED",
  "TWO_FACTOR_ENABLED",
  "TWO_FACTOR_DISABLED",
  "TWO_FACTOR_BACKUP_CODES_REGENERATED",
  "OPERATOR_CLI_ADMIN_RECOVER",
  "OPERATOR_CLI_PASSWORD_RESET",
  "IDENTITY_PROVIDER_CREATED",
  "IDENTITY_PROVIDER_UPDATED",
  "IDENTITY_PROVIDER_DELETED",
  "IDENTITY_PROVIDER_ENABLED",
  "IDENTITY_PROVIDER_DISABLED",
  "IDENTITY_LINK_CREATED",
  "IDENTITY_LINK_REMOVED",
  "PASSWORD_LOGIN_DISABLED",
  "PASSWORD_LOGIN_ENABLED",
  "FILE_UPLOADED",
  "FILE_DELETED",
  "FOLDER_DELETED",
  "TRANSFER_CANCELED",
  "TRANSFER_EXPIRED",
  "SHARE_CREATED",
  "SHARE_UPDATED",
  "SHARE_PASSWORD_CHANGED",
  "SHARE_ITEMS_CHANGED",
  "SHARE_RECIPIENTS_CHANGED",
  "SHARE_DELETED",
  "REVERSE_SHARE_CREATED",
  "REVERSE_SHARE_UPDATED",
  "REVERSE_SHARE_PASSWORD_CHANGED",
  "REVERSE_SHARE_DELETED",
  "REVERSE_SHARE_UPLOAD_COMPLETED",
  "REVERSE_SHARE_INVITES_CHANGED",
  "RECEIVED_FILE_UPLOADED",
  "RECEIVED_FILE_DELETED",
  "RECEIVED_FILE_MOVED",
  "BRANDING_LOGO_CHANGED",
  "BRANDING_LOGO_RESET",
  "BRANDING_COVER_CHANGED",
  "BRANDING_COVER_RESET",
  "PUBLIC_URL_CHANGED",
  "BACKUP_SCHEDULE_CHANGED",
  "BACKUP_CREATED",
  "BACKUP_DOWNLOADED",
  "BACKUP_DELETED",
] as const;
export type AuditAction = (typeof AUDIT_ACTIONS)[number];

export function isAuditAction(value: string): value is AuditAction {
  return (AUDIT_ACTIONS as readonly string[]).includes(value);
}

/** The kinds of record an event can act on; each has a label under `audit.targets`. */
export const AUDIT_TARGETS = [
  "user",
  "file",
  "folder",
  "share",
  "reverse_share",
  "received_file",
  "setting",
  "provider",
  "identity_link",
  "session",
  "trusted_device",
  "invite",
  "job",
  "branding_asset",
  "tus_upload",
  "s3_multipart_upload",
  "system",
] as const;
export type AuditTarget = (typeof AUDIT_TARGETS)[number];

export function isAuditTarget(value: string): value is AuditTarget {
  return (AUDIT_TARGETS as readonly string[]).includes(value);
}

export const SMTP_SECURITY_MODES = [
  "starttls",
  "implicit",
  "none",
] as const satisfies readonly SmtpSecurity[];

export type QuotaMode = "inherit" | "unlimited" | "bytes";

export function isUserRole(value: string): value is UserRole {
  return (USER_ROLES as readonly string[]).includes(value);
}
