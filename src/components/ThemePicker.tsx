import { Check } from "lucide-react";
import { t } from "../lib/i18n";
import { useApp, type Theme } from "../lib/nav";
import { cx } from "./ui";

const SWATCHES = {
  light: { bg: "#f7f7f6", panel: "#ffffff", line: "#e5e5e2", ink: "#111111" },
  dark: { bg: "#0b0b0b", panel: "#181818", line: "#262626", ink: "#f2f2f0" },
};

function Swatch({ tone, clip }: { tone: keyof typeof SWATCHES; clip?: string }) {
  const c = SWATCHES[tone];
  return (
    <div className="absolute inset-0 flex gap-1.5 p-2" style={{ background: c.bg, clipPath: clip }}>
      <div className="w-5 rounded-[3px]" style={{ background: c.panel, boxShadow: `inset 0 0 0 1px ${c.line}` }} />
      <div className="flex flex-1 flex-col gap-1 rounded-[3px] p-1.5" style={{ background: c.panel, boxShadow: `inset 0 0 0 1px ${c.line}` }}>
        <span className="h-1 w-8 max-w-full rounded-full" style={{ background: c.ink }} />
        <span className="h-1 w-12 max-w-full rounded-full opacity-30" style={{ background: c.ink }} />
        <span className="mt-auto h-3 w-full rounded-[2px] opacity-15" style={{ background: c.ink }} />
      </div>
    </div>
  );
}

function ThemeTile({ value, label, active, wide, onPick }: { value: Theme; label: string; active: boolean; wide: boolean; onPick: (v: Theme) => void }) {
  return (
    <button type="button" aria-pressed={active} onClick={() => onPick(value)} className="group flex min-w-0 flex-col gap-2 text-left">
      <span className={cx("relative block h-20 overflow-hidden rounded-lg border transition-[box-shadow,border-color] touch:h-24", wide && "md:h-28", active ? "border-fg ring-3 ring-fg/10" : "border-line group-hover:border-fg/30")}>
        {value === "system" ? (
          <>
            <Swatch tone="light" />
            <Swatch tone="dark" clip="polygon(100% 0, 100% 100%, 0 100%)" />
          </>
        ) : (
          <Swatch tone={value} />
        )}
      </span>
      <span className="flex items-start gap-1.5 text-xs">
        <span className={cx("flex size-3.5 shrink-0 items-center justify-center rounded-full border", active ? "primary border-transparent text-accent-fg" : "border-fg/25")}>
          {active && <Check className="size-2.5" strokeWidth={3} />}
        </span>
        <span className={cx("leading-tight", active ? "font-medium text-fg" : "text-muted")}>{label}</span>
      </span>
    </button>
  );
}

export function ThemePicker({ wide = false }: { wide?: boolean }) {
  const { theme, setTheme } = useApp();
  return (
    <div className={cx("grid grid-cols-3 gap-3", !wide && "sm:max-w-md")} role="group" aria-label={t("Theme")}>
      <ThemeTile value="system" label={t("Match system")} active={theme === "system"} wide={wide} onPick={setTheme} />
      <ThemeTile value="light" label={t("Light")} active={theme === "light"} wide={wide} onPick={setTheme} />
      <ThemeTile value="dark" label={t("Dark")} active={theme === "dark"} wide={wide} onPick={setTheme} />
    </div>
  );
}
