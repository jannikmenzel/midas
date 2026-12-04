import { useState } from "react";
import { Loader2, Trash2 } from "lucide-react";
import type { ReactNode } from "react";
import { t } from "../lib/i18n";
import { Button } from "./ui";

function useBusy(onConfirm: () => void | Promise<void>) {
  const [busy, setBusy] = useState(false);
  const press = async () => {
    setBusy(true);
    try {
      await onConfirm();
    } finally {
      setBusy(false);
    }
  };
  return { busy, press };
}

export function DeleteButton({
  onConfirm,
  label = t("Delete"),
  size = "md",
  collapse,
  variant = "danger",
  icon = <Trash2 className="size-3.5" />,
  className,
}: {
  onConfirm: () => void | Promise<void>;
  label?: string;
  size?: "sm" | "md";
  collapse?: boolean;
  variant?: "primary" | "secondary" | "ghost" | "danger";
  icon?: ReactNode | null;
  className?: string;
}) {
  const { busy, press } = useBusy(onConfirm);
  return (
    <Button variant={variant} size={size} collapse={collapse} loading={busy} icon={icon} className={className} onClick={press}>
      {label}
    </Button>
  );
}

export function DeleteIcon({ onConfirm, label = t("Delete") }: { onConfirm: () => void | Promise<void>; label?: string }) {
  const { busy, press } = useBusy(onConfirm);
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={busy}
      onClick={(e) => {
        e.stopPropagation();
        void press();
      }}
      className="inline-flex size-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-neg/10 hover:text-neg touch:size-10"
    >
      {busy ? <Loader2 className="size-3.5 animate-spin touch:size-4" /> : <Trash2 className="size-3.5" />}
    </button>
  );
}
