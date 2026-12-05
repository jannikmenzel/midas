import type { ChangeEvent, InputHTMLAttributes } from "react";
import { Input } from "@mid/ui";
import { compactIban, iban } from "../lib/iban";

export function IbanInput({ value, onChange, ...rest }: Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange"> & { value: string; onChange: (compact: string) => void }) {
  const change = (e: ChangeEvent<HTMLInputElement>) => {
    const el = e.target;
    const before = compactIban(el.value.slice(0, el.selectionStart ?? el.value.length)).length;
    const next = iban(el.value);
    onChange(compactIban(next));
    let pos = 0;
    for (let seen = 0; pos < next.length && seen < before; pos++) if (next[pos] !== " ") seen++;
    requestAnimationFrame(() => {
      if (document.activeElement === el) el.setSelectionRange(pos, pos);
    });
  };
  return <Input {...rest} value={iban(value)} onChange={change} autoCapitalize="characters" autoComplete="off" spellCheck={false} />;
}
