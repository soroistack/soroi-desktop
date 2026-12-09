import { analytics } from "@soroi/sdk/analytics";
import { createSoroi } from "@soroi/sdk/client";
import { errors } from "@soroi/sdk/errors";

// Soroi Errors and Analytics through @soroi/sdk. The project key is public: every browser sees it.
// The key makes its own Errors project; the site id keeps the existing Analytics site.
const SOROI_KEY = "pk_6c97499f1e680638c8a00def986cc3fa";
const ANALYTICS_SITE = "97e06d37-9253-4f9a-8f65-c6c64b1579fc";

// Runs once in the browser, before React hydrates. Only production builds report.
export function startTelemetry() {
  if (!import.meta.env.PROD || typeof window === "undefined") return;
  createSoroi({
    publicKey: SOROI_KEY,
    environment: "production",
    use: [errors(), analytics({ site: ANALYTICS_SITE })],
  });
}
