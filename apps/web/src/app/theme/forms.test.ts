import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";

// jsdom does not lay pages out, so the rule and its wiring are checked here;
// the spacing itself is checked by eye on a running instance.
const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

describe("form spacing", () => {
  test("every validation message keeps room above the next label", () => {
    expect(read("./forms.css")).toMatch(
      /\.ant-form-item \.ant-form-item-explain \{\s*padding-bottom: 4px;\s*\}/,
    );
  });

  test("the rule is loaded for the whole app, after antd's reset", () => {
    const main = read("../../main.tsx");
    const reset = main.indexOf('import "antd/dist/reset.css";');
    const forms = main.indexOf('import "./app/theme/forms.css";');
    expect(reset).toBeGreaterThanOrEqual(0);
    expect(forms).toBeGreaterThan(reset);
  });
});
