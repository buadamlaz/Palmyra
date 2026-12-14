import { screen } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { renderFeature } from "../../test/renderFeature";
import { NoValue } from "./NoValue";

describe("NoValue", () => {
  test("draws a quiet dash and reads as words, not as punctuation", async () => {
    await renderFeature(<NoValue />);
    const mark = screen.getByTestId("no-value");
    expect(mark.className).toContain("ant-typography-secondary");
    expect(mark.querySelector("[aria-hidden=true]")?.textContent).toBe("—");
    expect(screen.getByText("No value")).toBeDefined();
  });

  test("speaks the reader's language", async () => {
    await renderFeature(<NoValue />, { locale: "tr-TR" });
    expect(screen.getByText("Değer yok")).toBeDefined();
  });
});
