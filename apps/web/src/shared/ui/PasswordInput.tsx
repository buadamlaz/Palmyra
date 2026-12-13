import { IconEye, IconEyeClosed } from "@tabler/icons-react";
import { type GetProps, Input } from "antd";

type PasswordInputProps = GetProps<typeof Input.Password>;

const ICON = { "aria-hidden": true, focusable: "false", width: 18, height: 18 } as const;

const renderVisibilityIcon = (visible: boolean) =>
  visible ? <IconEye {...ICON} /> : <IconEyeClosed {...ICON} />;

/**
 * Every password field of the app: antd's `Input.Password` with the Tabler
 * eye icons for the visibility toggle (closed eye while the password is
 * hidden). All props, the ref included, are passed through, so a caller can
 * still set `visibilityToggle` or its own `iconRender`.
 */
export function PasswordInput(props: PasswordInputProps) {
  return <Input.Password iconRender={renderVisibilityIcon} {...props} />;
}
