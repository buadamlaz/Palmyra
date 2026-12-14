import { render, screen } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { ActionsHeader } from "./ActionsHeader";

describe("ActionsHeader", () => {
  test("is read by screen readers but takes no room in the narrow column", () => {
    render(<ActionsHeader label="Actions" />);
    const label = screen.getByText("Actions");
    expect(label.style.position).toBe("absolute");
    expect(label.style.width).toBe("1px");
    expect(label.style.clipPath).toBe("inset(50%)");
    expect(label.style.padding).toBe("0px");
    expect(label.style.border).toMatch(/^0/);
  });
});
