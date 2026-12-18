import { Form } from "antd";
import { type ReactNode, useContext, useState } from "react";
import { useTranslation } from "react-i18next";
import { CaptchaWidget } from "./CaptchaWidget";
import { CaptchaContext, type CaptchaForm } from "./context";

export interface FormCaptcha {
  /** The box as a field of the form; `null` when this form asks for none. */
  field: ReactNode;
  answer: string | null;
  /** Whether the form may be sent; says what is missing when it may not. */
  passed: () => boolean;
  /** An answer counts once: every refused attempt needs a new one. */
  renew: () => void;
}

/** The bot check of one public form. */
export function useCaptcha(form: CaptchaForm): FormCaptcha {
  const { t } = useTranslation("common");
  const config = useContext(CaptchaContext);
  const [answer, setAnswer] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);
  const [round, setRound] = useState(0);
  const asked = config?.[form] === true ? config : null;
  return {
    field:
      asked === null ? null : (
        <Form.Item
          {...(missing ? { validateStatus: "error" as const, help: t("captcha.required") } : {})}
        >
          <CaptchaWidget
            key={round}
            provider={asked.provider}
            siteKey={asked.siteKey}
            onAnswer={(next) => {
              setAnswer(next);
              setMissing(false);
            }}
          />
        </Form.Item>
      ),
    answer,
    passed: () => {
      const passed = asked === null || answer !== null;
      setMissing(!passed);
      return passed;
    },
    renew: () => {
      if (asked !== null) {
        setAnswer(null);
        setRound((current) => current + 1);
      }
    },
  };
}
