import { defineConfig, mergeConfig } from "vitest/config";
import viteConfig from "./vite.config.ts";

export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      environment: "jsdom",
      // Ant Design forms under jsdom are slow; the 5 s default fails
      // interaction-heavy tests on loaded machines without any real defect.
      testTimeout: 15_000,
      execArgv: ["--no-experimental-webstorage"],
      include: ["src/**/*.test.{ts,tsx}"],
      setupFiles: ["./src/test/setup.ts"],
    },
  }),
);
