import { useEffect, useState } from "react";
import { Loader2, Trash2 } from "lucide-react";
import type { ReactNode } from "react";
import { t } from "../lib/i18n";
import { isTouch } from "../lib/platform";
import { Button, cx } from "./ui";

const again = () => (isTouch() ? t("Tap again to delete") : t("Click again to delete"));
const ARMED = "border-neg bg-neg text-white hover:bg-neg hover:opacity-90";

function useConfirm(onConfirm: () => void | Promise<void>) {
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const id = setTimeout(() => setArmed(false), 4000);
    return () => clearTimeout(id);
  }, [armed]);
  const press = async () => {
    if (!armed) return setArmed(true);
    setBusy(true);
    try {
      await onConfirm();
    } finally {
      setBusy(false);
      setArmed(false);
    }
  };
  return { armed, busy, press };
}

export function DeleteButton({
  onConfirm,
  label = t("Delete"),
  size = "md",
  collapse,
  variant = "danger",
  icon = <Trash2 className="size-3.5" />,
  armedClassName = ARMED,
}: {
  onConfirm: () => void | Promise<void>;
  label?: string;
  size?: "sm" | "md";
  collapse?: boolean;
  variant?: "primary" | "secondary" | "ghost" | "danger";
  icon?: ReactNode | null;
  armedClassName?: string;
}) {
  const { armed, busy, press } = useConfirm(onConfirm);
  return (
    <Button
      variant={variant}
      size={size}
      collapse={collapse}
      loading={busy}
      icon={icon}
      title={armed ? again() : undefined}
      className={cx(armed && armedClassName)}
      onClick={press}
    >
      <span className="grid">
        <span className={cx("[grid-area:1/1]", armed && "invisible")}>{label}</span>
        <span className={cx("[grid-area:1/1]", !armed && "invisible")} aria-hidden={!armed}>
          {t("Sure?")}
        </span>
      </span>
    </Button>
  );
}

export function DeleteIcon({ onConfirm, label = t("Delete") }: { onConfirm: () => void | Promise<void>; label?: string }) {
  const { armed, busy, press } = useConfirm(onConfirm);
  return (
    <button
      type="button"
      aria-label={armed ? again() : label}
      title={armed ? again() : label}
      disabled={busy}
      onClick={(e) => {
        e.stopPropagation();
        void press();
      }}
      className={cx(
        "inline-flex size-7 shrink-0 items-center justify-center rounded-md transition-colors touch:size-10",
        armed ? "bg-neg text-white" : "text-muted hover:bg-neg/10 hover:text-neg",
      )}
    >
      {busy ? <Loader2 className="size-3.5 animate-spin touch:size-4" /> : <Trash2 className="size-3.5" />}
    </button>
  );
}
