import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../styles/tokens.css";
import { ErrorBoundary } from "../../lib/ErrorBoundary";
import { OnboardingApp } from "./OnboardingApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary title="Onboarding">
      <OnboardingApp />
    </ErrorBoundary>
  </StrictMode>,
);
