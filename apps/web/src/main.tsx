import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource/noto-sans-arabic/400.css";
import "@fontsource/noto-sans-arabic/600.css";
import "@fontsource/outfit/400.css";
import "@fontsource/outfit/500.css";
import "@fontsource/outfit/600.css";
import "@fontsource/outfit/700.css";
import "antd/dist/reset.css";
import "./app/theme/forms.css";
import { z } from "zod";
import { App } from "./app/App";

// zod compiles object parsers with `new Function` when it can; the CSP forbids
// eval, so every probe would be blocked and reported. Parse without it.
z.config({ jitless: true });

const container = document.getElementById("root");
if (!container) {
  throw new Error("Root element #root not found");
}

createRoot(container).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
