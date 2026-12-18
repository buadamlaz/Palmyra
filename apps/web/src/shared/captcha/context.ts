import { createContext } from "react";
import type { components } from "../api/schema";

export type CaptchaConfig = components["schemas"]["BootstrapCaptcha"];
export type CaptchaProvider = components["schemas"]["CaptchaProvider"];

/** The forms that can ask for the bot check. */
export type CaptchaForm = "login" | "passwordReset" | "receive" | "sharePassword";

/** The bot check this visitor is asked for; `null` while there is none. */
export const CaptchaContext = createContext<CaptchaConfig | null>(null);
