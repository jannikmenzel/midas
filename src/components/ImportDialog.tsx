import { useEffect, useRef, useState } from "react";
import { FileUp } from "lucide-react";
import { api, errorMessage, type Account, type CsvMapping, type CsvPreview } from "../lib/api";
import { t } from "../lib/i18n";
import { dataChanged } from "../lib/nav";
import { Button, cx, Dialog, Field, PickSelect, useToast } from "./ui";
import { useMoment } from "./ActionMoment";

const COLUMNS: { key: keyof CsvMapping; label: string }[] = [
  { key: "date_col", label: t("Booking date") },
  { key: "amount_col", label: t("Amount") },
  { key: "debit_col", label: t("Debit") },
  { key: "credit_col", label: t("Credit") },
  { key: "counterparty_col", label: t("Recipient / sender") },
  { key: "purpose_col", label: t("Purpose") },
  { key: "iban_col", label: "IBAN" },
  { key: "value_date_col", label: t("Value date") },
];

export async function readBytes(file: File): Promise<number[]> {
  return Array.from(new Uint8Array(await file.arrayBuffer()));
}

export function ImportDialog({ open, onClose, accounts, accountId }: { open: boolean; onClose: () => void; accounts: Account[]; accountId?: string }) {
  const toast = useToast();
  const moment = useMoment();
  const input = useRef<HTMLInputElement>(null);
  const [account, setAccount] = useState("");
  const [file, setFile] = useState<{ name: string; bytes: number[] } | null>(null);
  const [preview, setPreview] = useState<CsvPreview | null>(null);
  const [mapping, setMapping] = useState<CsvMapping | null>(null);
  const [busy, setBusy] = useState(false);
  const usable = accounts.filter((a) => !a.archived && (a.kind === "checking" || a.kind === "savings" || a.kind === "credit_card" || a.kind === "cash" || a.kind === "depot"));

  useEffect(() => {
    if (!open) return;
    setAccount(accountId ?? usable[0]?.id ?? "");
    setFile(null);
    setPreview(null);
    setMapping(null);
  }, [open]);

  const pick = async (f: File | undefined) => {
    if (!f) return;
    try {
      const bytes = await readBytes(f);
      const p = await api.csvPreview(bytes);
      setFile({ name: f.name, bytes });
      setPreview(p);
      setMapping(p.mapping);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      if (input.current) input.current.value = "";
    }
  };

  const header = mapping?.header_row ?? null;
  const headerCells = preview && header !== null ? preview.rows[header] : null;
  const width = preview ? Math.max(...preview.rows.map((r) => r.length)) : 0;
  const columnOptions = [{ value: "", label: "–" }, ...Array.from({ length: width }, (_, i) => ({ value: String(i), label: headerCells?.[i] || t("Column {n}", { n: i + 1 }) }))];
  const sample = preview ? preview.rows.slice(header === null ? 0 : header + 1, (header === null ? 0 : header + 1) + 5) : [];

  const run = async () => {
    if (!file || !mapping || !account) return;
    setBusy(true);
    try {
      const source = file;
      onClose();
      await moment.run(
        { title: t("Importing transactions…") },
        () => api.csvImport(account, source.name, source.bytes, mapping),
        (r) => ({
          title: r.imported ? t("{n} transactions imported", { n: r.imported }) : t("Nothing new to import"),
          detail: t("{duplicates} already there, {skipped} skipped", { duplicates: r.duplicates, skipped: r.skipped }),
        }),
      );
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("Import bank statement")}
      wide
      footer={
        <>
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} disabled={!preview || !account} onClick={run}>
            {t("Import")}
          </Button>
        </>
      }
    >
      <Field label={t("Into account")}>
        <PickSelect value={account} onChange={setAccount} options={usable.map((a) => ({ value: a.id, label: a.name, color: a.color }))} placeholder={t("Choose…")} />
      </Field>
      <input ref={input} type="file" accept=".csv,.txt,text/csv" className="hidden" onChange={(e) => pick(e.target.files?.[0])} />
      <button
        type="button"
        onClick={() => input.current?.click()}
        className="flex items-center gap-3 rounded-md border border-dashed border-line px-4 py-4 text-left text-body hover:bg-subtle"
      >
        <FileUp className="size-4 text-muted" />
        <span className="flex flex-col">
          <span className="font-medium">{file ? file.name : t("Choose CSV file")}</span>
          <span className="text-xs text-muted">{t("Export it from online banking. Midas recognises the columns of most German banks.")}</span>
        </span>
      </button>
      {preview && mapping && (
        <>
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <Field label={t("Header row")} className="col-span-2 sm:col-span-4">
              <PickSelect
                value={header === null ? "" : String(header)}
                onChange={(v) => setMapping({ ...mapping, header_row: v === "" ? null : Number(v) })}
                options={[{ value: "", label: t("None") }, ...preview.rows.slice(0, 20).map((r, i) => ({ value: String(i), label: `${i + 1}: ${r.slice(0, 3).join(" · ")}` }))]}
              />
            </Field>
            {COLUMNS.map((c) => (
              <Field key={c.key} label={c.label}>
                <PickSelect
                  value={mapping[c.key] === null ? "" : String(mapping[c.key])}
                  onChange={(v) => setMapping({ ...mapping, [c.key]: v === "" ? null : Number(v) })}
                  options={columnOptions}
                />
              </Field>
            ))}
          </div>
          <div className="overflow-x-auto rounded-md border border-line">
            <table className="w-full text-xs">
              <tbody>
                {sample.map((r, i) => (
                  <tr key={i} className="border-b border-line last:border-0">
                    {r.map((cell, j) => {
                      const used = COLUMNS.some((c) => mapping[c.key] === j);
                      return (
                        <td key={j} className={cx("max-w-48 truncate px-2 py-1.5 whitespace-nowrap", used ? "text-fg" : "text-muted/60")}>
                          {cell}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="text-xs text-muted">{t("Transactions that were already imported are skipped. Your rules sort the new ones automatically.")}</p>
        </>
      )}
    </Dialog>
  );
}
