import { screen } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { renderFeature } from "../../test/renderFeature";
import { DateTimeText } from "./DateTimeText";

const MOMENT = "2026-12-14T10:05:00Z";

describe("DateTimeText", () => {
  test("keeps the date and the time on one line and marks the exact moment", async () => {
    const { view } = await renderFeature(<DateTimeText value={MOMENT} />);
    const { container } = view;
    const time = container.querySelector("time");
    expect(time?.getAttribute("dateTime")).toBe(MOMENT);
    expect(time?.textContent).toBe(
      new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeStyle: "short" }).format(
        new Date(MOMENT),
      ),
    );
    expect(time?.parentElement?.style.whiteSpace).toBe("nowrap");
  });

  test("is written in the reader's language and can be quiet", async () => {
    await renderFeature(<DateTimeText value={MOMENT} secondary />, { locale: "ru-RU" });
    const text = new Intl.DateTimeFormat("ru-RU", {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(new Date(MOMENT));
    expect(screen.getByText(text).closest(".ant-typography-secondary")).not.toBeNull();
  });
});
