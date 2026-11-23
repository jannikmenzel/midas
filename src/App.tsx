import { useEffect } from "react";
import { PageHeader } from "./components/ui";
import { t } from "./lib/i18n";
import { dismissSplash } from "./lib/splash";

export default function App() {
  useEffect(() => {
    dismissSplash();
  }, []);

  return (
    <div className="relative isolate h-full overflow-y-auto">
      <div className="sky" />
      <main className="anim-page mx-auto w-full max-w-5xl px-4 pt-8 sm:px-6 sm:pt-12">
        <PageHeader title="Midas" subtitle={t("Personal finance")} />
      </main>
    </div>
  );
}
