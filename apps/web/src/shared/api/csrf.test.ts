import { expect, test } from "vitest";
import { CSRF_COOKIE, CSRF_HEADER, readCookie } from "./csrf";

test("the CSRF cookie and header names", () => {
  expect(CSRF_COOKIE).toBe("palmyra_csrf");
  expect(CSRF_HEADER).toBe("X-Palmyra-CSRF");
});

test.each([
  ["palmyra_csrf2=wrong; palmyra_csrf=correct", "correct"],
  ["palmyra_csrf=correct; palmyra_csrf2=wrong", "correct"],
  ["xpalmyra_csrf=wrong;palmyra_csrf=correct", "correct"],
  ["palmyra_csrf=a=b", "a=b"],
  ["palmyra_csrf=", ""],
  ["palmyra_csrf2=wrong; xpalmyra_csrf=wrong", null],
  ["", null],
])("readCookie in %j", (cookies, expected) => {
  expect(readCookie(CSRF_COOKIE, cookies)).toBe(expected);
});

test("cookie names are matched literally, not as patterns", () => {
  expect(readCookie("palmyra.csrf", "palmyra_csrf=x; palmyraXcsrf=y")).toBeNull();
  expect(readCookie(".*", "palmyra_csrf=x")).toBeNull();
});
