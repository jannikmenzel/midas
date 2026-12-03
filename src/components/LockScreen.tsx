import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Fingerprint, Lock } from "lucide-react";
import { api, errorMessage } from "../lib/api";
import { t } from "../lib/i18n";
import { IS_MAC, isTouch, showKeyboard } from "../lib/platform";
import { Button, cx, useToast } from "./ui";
import { useBackClose, useEscape } from "./overlay";

export const PIN_LENGTH = 5;

export const PIN_CHANGED = "pin-changed";

export const BIOMETRICS = IS_MAC ? "Touch ID" : t("Fingerprint or face");

export const pinDigits = (value: string) => value.replace(/\D/g, "").slice(0, PIN_LENGTH);

export function usePinCooldown() {
  const [cooling, setCooling] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>();
  const check = useCallback(async () => {
    try {
      const seconds = await api.pinCooldown();
      if (!seconds) return;
      clearTimeout(timer.current);
      setCooling(true);
      timer.current = setTimeout(() => setCooling(false), seconds * 1000);
    } catch {
    }
  }, []);
  useEffect(() => {
    check();
    return () => clearTimeout(timer.current);
  }, [check]);
  return [cooling, check] as const;
}

export function PinInput({
  label,
  value,
  onChange,
  autoFocus,
  invalid,
  disabled,
}: {
  label?: string;
  value: string;
  onChange: (value: string) => void;
  autoFocus?: boolean;
  invalid?: boolean;
  disabled?: boolean;
}) {
  const [focused, setFocused] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const active = Math.min(value.length, PIN_LENGTH - 1);
  useEffect(() => {
    if (!autoFocus || disabled) return;
    input.current?.focus();
    showKeyboard();
  }, [autoFocus, disabled]);
  return (
    <label className={cx("flex flex-col items-center gap-2", disabled && "opacity-50")}>
      {label && <span className="text-xs font-medium text-muted">{label}</span>}
      <span className="relative flex gap-3">
        <input
          ref={input}
          aria-label={label ? undefined : "PIN"}
          aria-invalid={invalid || undefined}
          type="password"
          inputMode="numeric"
          autoComplete="off"
          value={value}
          disabled={disabled}
          onChange={(e) => onChange(pinDigits(e.target.value))}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          className="absolute inset-0 cursor-text caret-transparent opacity-0 disabled:cursor-not-allowed"
        />
        {Array.from({ length: PIN_LENGTH }, (_, i) => (
          <span
            key={i}
            aria-hidden
            className={cx(
              "field flex size-12 items-center justify-center rounded-lg border",
              invalid ? "border-neg bg-neg/10" : focused && i === active ? "border-fg ring-3 ring-fg/10" : "border-line",
            )}
          >
            {i < value.length && <span className="anim-pop size-2.5 rounded-full bg-fg" />}
          </span>
        ))}
      </span>
    </label>
  );
}

export function PinScreen({ title, children, className, ready = true }: { title: string; children: ReactNode; className?: string; ready?: boolean }) {
  return (
    <div
      className={cx("isolate flex h-full flex-col items-center justify-center px-4", className ?? "relative")}
      onClick={(e) => e.currentTarget.querySelector<HTMLInputElement>("input:not(:disabled)")?.focus()}
    >
      <div className="sky" aria-hidden />
      <div className="fixed inset-x-0 top-0 h-12" data-tauri-drag-region />
      {ready && (
        <div className="anim-page floating flex w-full max-w-80 flex-col items-center gap-5 rounded-xl border border-line bg-panel px-6 py-8">
          <Lock className="size-5 text-muted" />
          <h1 className="font-serif text-[22px] leading-tight">{title}</h1>
          {children}
        </div>
      )}
    </div>
  );
}

export function LockScreen({ onUnlock, ready }: { onUnlock: () => void; ready?: boolean }) {
  const [pin, setPin] = useState("");
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);
  const [cooling, checkCooldown] = usePinCooldown();
  const [bio, setBio] = useState<boolean | null>(null);
  const [prompting, setPrompting] = useState(false);
  const asked = useRef(false);

  useEffect(() => {
    api
      .biometricsStatus()
      .then((s) => setBio(s.enabled))
      .catch(() => setBio(false));
  }, []);

  const biometrics = useCallback(async () => {
    setPrompting(true);
    const ok = await api.unlockBiometrics().catch(() => false);
    if (ok) return onUnlock();
    setPrompting(false);
  }, [onUnlock]);

  useEffect(() => {
    if (!bio || ready === false) return;
    const auto = () => {
      if (asked.current || document.visibilityState !== "visible" || (!isTouch() && !document.hasFocus())) return;
      asked.current = true;
      biometrics();
    };
    auto();
    window.addEventListener("focus", auto);
    document.addEventListener("visibilitychange", auto);
    return () => {
      window.removeEventListener("focus", auto);
      document.removeEventListener("visibilitychange", auto);
    };
  }, [bio, ready, biometrics]);

  const submit = async (value: string) => {
    setBusy(true);
    const ok = await api.unlock(value).catch(() => false);
    if (ok) return onUnlock();
    setWrong(true);
    setPin("");
    setBusy(false);
    checkCooldown();
  };

  return (
    <PinScreen title={t("Midas is locked")} ready={ready}>
      <PinInput
        value={pin}
        autoFocus={bio === false || (bio === true && !isTouch())}
        invalid={wrong || cooling}
        disabled={cooling}
        onChange={(value) => {
          if (busy) return;
          setPin(value);
          setWrong(false);
          if (value.length === PIN_LENGTH) submit(value);
        }}
      />
      {bio && (
        <Button variant="ghost" icon={<Fingerprint className="size-4" />} onClick={biometrics} disabled={prompting}>
          {BIOMETRICS}
        </Button>
      )}
    </PinScreen>
  );
}

export type PinMode = "set" | "change" | "off";

export function PinFlow({ mode, onClose, onDone }: { mode: PinMode; onClose: () => void; onDone: (enabled: boolean) => void }) {
  const toast = useToast();
  const steps = mode === "off" ? (["current"] as const) : mode === "change" ? (["current", "new", "repeat"] as const) : (["new", "repeat"] as const);
  const [step, setStep] = useState(0);
  const [values, setValues] = useState({ current: "", new: "", repeat: "" });
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);
  const [cooling, checkCooldown] = usePinCooldown();
  const key = steps[step];
  useEscape(true, onClose);
  useBackClose(true, onClose);

  const save = async (current: string | null, pin: string | null) => {
    try {
      const on = await api.setPin(current, pin);
      window.dispatchEvent(new CustomEvent(PIN_CHANGED, { detail: on }));
      toast.success(!on ? t("App lock turned off") : mode === "set" ? t("Midas is now protected") : t("Your new PIN is active"));
      onDone(on);
    } catch (e) {
      toast.error(errorMessage(e));
      setValues({ current: "", new: "", repeat: "" });
      setStep(0);
      setBusy(false);
    }
  };

  const fail = (field: keyof typeof values) => {
    setValues((v) => ({ ...v, [field]: "" }));
    setWrong(true);
    setBusy(false);
  };

  const submit = async (next: typeof values) => {
    setBusy(true);
    if (key === "current") {
      const ok = await api.unlock(next.current).catch(() => false);
      if (!ok) {
        fail("current");
        return checkCooldown();
      }
      if (mode === "off") return save(next.current, null);
    }
    if (key === "repeat") {
      if (next.repeat !== next.new) return fail("repeat");
      return save(mode === "change" ? next.current : null, next.new);
    }
    setStep(step + 1);
    setBusy(false);
  };

  const label = key === "current" ? t("Current PIN") : key === "new" ? t("New PIN") : t("Repeat PIN");
  const title = mode === "off" ? t("Turn off app lock") : mode === "change" ? t("Change PIN") : t("Set PIN");

  return createPortal(
    <PinScreen title={title} className="anim-pop fixed inset-0 z-50 bg-bg">
      <PinInput
        key={key}
        label={label}
        value={values[key]}
        autoFocus
        invalid={wrong || (key === "current" && cooling)}
        disabled={key === "current" && cooling}
        onChange={(value) => {
          if (busy) return;
          const next = { ...values, [key]: value };
          setValues(next);
          setWrong(false);
          if (value.length === PIN_LENGTH) submit(next);
        }}
      />
      <Button className="w-full" onClick={onClose}>
        {t("Cancel")}
      </Button>
    </PinScreen>,
    document.body,
  );
}
