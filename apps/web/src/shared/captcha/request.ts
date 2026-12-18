export const CAPTCHA_HEADER = "X-Captcha-Token";

/** The answer of the bot check travels beside the request body. */
export interface WithCaptcha {
  captcha: string | null;
}

export function captchaHeaders(answer: string | null): { headers?: Record<string, string> } {
  return answer === null ? {} : { headers: { [CAPTCHA_HEADER]: answer } };
}
