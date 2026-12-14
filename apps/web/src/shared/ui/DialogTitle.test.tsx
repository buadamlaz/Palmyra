import { IconTrash } from "@tabler/icons-react";
import { render, screen } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { DialogTitle } from "./DialogTitle";

describe("DialogTitle", () => {
  test("shows the action icon before the title, hidden from screen readers", () => {
    const { container } = render(<DialogTitle icon={IconTrash}>Delete items</DialogTitle>);
    const icon = container.querySelector("svg");
    expect(icon?.getAttribute("aria-hidden")).toBe("true");
    expect(icon?.getAttribute("width")).toBe("20");
    expect(screen.getByText("Delete items")).toBeDefined();
    expect(container.textContent).toBe("Delete items");
  });

  test("a subtitle goes on a quieter second line", () => {
    render(
      <DialogTitle icon={IconTrash} subtitle="Files / Reports">
        Upload
      </DialogTitle>,
    );
    expect(screen.getByText("Upload")).toBeDefined();
    expect(screen.getByText("Files / Reports").className).toContain("ant-typography-secondary");
  });
});
