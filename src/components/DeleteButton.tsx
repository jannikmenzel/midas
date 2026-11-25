import { useEffect, useState } from "react";
import { Loader2, Trash2 } from "lucide-react";
import { t } from "../lib/i18n";
import { isTouch } from "../lib/platform";

const again = () => (isTouch() ? t("Tap again to delete") : t("Click again to delete"));
import { Button, cx } from "./ui";

function useArmed() {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const id = setTimeout(() => setArmed(false), 4000);
    return () => clearTimeout(id);
  }, [armed]);
  return [armed, setArmed] as const;
}

export function DeleteButton({ onConfirm, label = t("Delete"), size = "md" }: { onConfirm: () => void | Promise<void>; label?: string; size?: "sm" | "md" }) {
  const [armed, setArmed] = useArmed();
  const [busy, setBusy] = useState(false);
  return (
    <Button
      variant="danger"
      size={size}
      loading={busy}
      icon={<Trash2 className="size-3.5" />}
      onClick={async () => {
        if (!armed) return setArmed(true);
        setBusy(true);
        try {
          await onConfirm();
        } finally {
          setBusy(false);
          setArmed(false);
        }
      }}
    >
      {armed ? again() : label}
    </Button>
  );
}

export function DeleteIcon({ onConfirm, label = t("Delete") }: { onConfirm: () => void | Promise<void>; label?: string }) {
  const [armed, setArmed] = useArmed();
  const [busy, setBusy] = useState(false);
  return (
    <button
      type="button"
      aria-label={armed ? again() : label}
      title={armed ? again() : label}
      disabled={busy}
      onClick={async (e) => {
        e.stopPropagation();
        if (!armed) return setArmed(true);
        setBusy(true);
        try {
          await onConfirm();
        } finally {
          setBusy(false);
          setArmed(false);
        }
      }}
      className={cx(
        "inline-flex h-7 shrink-0 items-center justify-center gap-1 rounded-md text-xs transition-colors touch:h-10",
        armed ? "bg-neg/10 px-2 text-neg touch:px-3" : "w-7 text-muted hover:bg-neg/10 hover:text-neg touch:w-10",
      )}
    >
      {busy ? <Loader2 className="size-3.5 animate-spin" /> : <Trash2 className="size-3.5" />}
      {armed && !busy && t("Delete?")}
    </button>
  );
}
