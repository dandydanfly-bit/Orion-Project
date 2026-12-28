import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../styles/tokens.css";
import { ErrorBoundary } from "../../lib/ErrorBoundary";
import { SettingsApp } from "./SettingsApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary title="Settings">
      <SettingsApp />
    </ErrorBoundary>
  </StrictMode>,
);
