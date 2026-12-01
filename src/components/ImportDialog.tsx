import { useEffect, useRef, useState, type ReactNode } from "react";
import { FileUp } from "lucide-react";
import { api, errorMessage, type Account, type BalanceCheck, type Category, type CsvMapping, type ImportResult, type TradeMapping } from "../lib/api";
import { t } from "../lib/i18n";
import { dataChanged, useApp } from "../lib/nav";
import { useDebounced, useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { date, money } from "../lib/format";
import { translated, TRADE_KINDS } from "../lib/labels";
import { price, quantity } from "../lib/units";
import { Amount, Badge, Button, CategoryBadge, CategoryDot, cx, Dialog, Field, PickSelect, Segmented, useToast } from "./ui";
import { useMoment } from "./ActionMoment";

type Mapping = { header_row: number | null } & Record<string, string | number | null>;
type Picked = { name: string; bytes: number[] };
type Item = { date: string; title: string; detail: ReactNode; cents: number; color: string | null; duplicate: boolean };
type Draft = { items: Item[]; skipped: number; notes?: string[] };
type View = "list" | "table";

const mismatch = (b: BalanceCheck | null) =>
  b && b.file_cents !== b.midas_cents
    ? t("Balance on {date}: {file} in the file, {midas} in Midas. Check the opening balance of the account.", {
        date: date(b.date),
        file: money(b.file_cents),
        midas: money(b.midas_cents),
      })
    : null;

const otherCurrency = (n: number) => (n > 0 ? t("{n} rows in another currency are left out", { n }) : null);

const MODES = {
  transactions: {
    title: t("Import bank statement"),
    target: t("Into account"),
    list: t("Transactions"),
    hint: t("Export it from online banking. Midas recognises the columns of most German banks."),
    note: t("Transactions that were already imported are skipped. Your rules sort the new ones automatically."),
    running: t("Importing transactions…"),
    done: (n: number) => (n === 1 ? t("1 transaction imported") : t("{n} transactions imported", { n })),
    accounts: ["checking", "savings", "credit_card", "cash", "depot"],
    columns: [
      { key: "date_col", label: t("Booking date") },
      { key: "amount_col", label: t("Amount") },
      { key: "debit_col", label: t("Debit") },
      { key: "credit_col", label: t("Credit") },
      { key: "counterparty_col", label: t("Recipient / sender") },
      { key: "purpose_col", label: t("Purpose") },
      { key: "iban_col", label: "IBAN" },
      { key: "value_date_col", label: t("Value date") },
      { key: "currency_col", label: t("Currency") },
      { key: "balance_col", label: t("Balance") },
    ],
    preview: api.csvPreview,
    draft: async (account: string, file: Picked, mapping: Mapping, categories: Map<string, Category>): Promise<Draft> => {
      const d = await api.csvDraft(account, file.bytes, mapping as CsvMapping);
      return {
        skipped: d.skipped,
        notes: [otherCurrency(d.other_currency), mismatch(d.balance)].filter((n): n is string => Boolean(n)),
        items: d.rows.map((r) => {
          const c = r.category_id ? categories.get(r.category_id) : undefined;
          return {
            date: r.date,
            title: r.display_name ?? r.counterparty ?? r.purpose ?? "–",
            detail: c ? <CategoryBadge color={c.color}>{translated(c.name, c.builtin)}</CategoryBadge> : <span className="text-warn">{t("Uncategorized")}</span>,
            cents: r.amount_cents,
            color: c?.color ?? null,
            duplicate: r.duplicate,
          };
        }),
      };
    },
    import: (account: string, file: Picked, mapping: Mapping) => api.csvImport(account, file.name, file.bytes, mapping as CsvMapping),
  },
  trades: {
    title: t("Import orders"),
    target: t("Into depot"),
    list: t("Orders"),
    hint: t("Export the order history from your broker. Midas recognises columns like ISIN, quantity and price."),
    note: t("Orders that were already imported are skipped. Unknown securities are added."),
    running: t("Importing orders…"),
    done: (n: number) => (n === 1 ? t("1 order imported") : t("{n} orders imported", { n })),
    accounts: ["depot", "crypto"],
    columns: [
      { key: "date_col", label: t("Date") },
      { key: "kind_col", label: t("Type") },
      { key: "isin_col", label: "ISIN" },
      { key: "name_col", label: t("Security") },
      { key: "quantity_col", label: t("Quantity") },
      { key: "price_col", label: t("Price") },
      { key: "amount_col", label: t("Amount") },
      { key: "fees_col", label: t("Fees") },
      { key: "taxes_col", label: t("Taxes") },
    ],
    preview: api.tradeCsvPreview,
    draft: async (account: string, file: Picked, mapping: Mapping): Promise<Draft> => {
      const d = await api.tradeCsvDraft(account, file.bytes, mapping as TradeMapping);
      return {
        skipped: d.skipped,
        items: d.rows.map((r) => ({
          date: r.date,
          title: r.name,
          detail: (
            <>
              <span className="truncate">
                {TRADE_KINDS[r.kind]}
                {r.kind !== "dividend" && ` · ${quantity(r.quantity)} × ${price(r.price_micros)}`}
              </span>
              {r.new_security && <Badge tone="info">{t("New security")}</Badge>}
            </>
          ),
          cents: r.kind === "buy" ? -r.amount_cents : r.amount_cents,
          color: null,
          duplicate: r.duplicate,
        })),
      };
    },
    import: (account: string, file: Picked, mapping: Mapping) => api.tradeCsvImport(account, file.bytes, mapping as TradeMapping),
  },
};

export async function readBytes(file: File): Promise<number[]> {
  return Array.from(new Uint8Array(await file.arrayBuffer()));
}

function DraftRow({ item }: { item: Item }) {
  return (
    <li className={cx("flex items-center gap-3 border-b border-line px-3 py-2 last:border-0", item.duplicate && "opacity-50")}>
      <CategoryDot color={item.color} />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-body">{item.title}</span>
        <span className="mt-1 flex min-w-0 items-center gap-1.5 text-xs text-muted">
          <span className="shrink-0">{date(item.date)}</span>
          {item.detail}
          {item.duplicate && <Badge>{t("Already there")}</Badge>}
        </span>
      </span>
      <Amount cents={item.cents} className="shrink-0 text-body" />
    </li>
  );
}

export function ImportDialog({
  open,
  onClose,
  accounts,
  accountId,
  mode = "transactions",
}: {
  open: boolean;
  onClose: () => void;
  accounts: Account[];
  accountId?: string;
  mode?: keyof typeof MODES;
}) {
  const setup = MODES[mode];
  const toast = useToast();
  const moment = useMoment();
  const app = useApp();
  const input = useRef<HTMLInputElement>(null);
  const categories = useQuery(queries.categories());
  const [account, setAccount] = useState("");
  const [file, setFile] = useState<Picked | null>(null);
  const [preview, setPreview] = useState<{ rows: string[][]; mapping: Mapping } | null>(null);
  const [mapping, setMapping] = useState<Mapping | null>(null);
  const [view, setView] = useState<View>("list");
  const [draft, setDraft] = useState<Draft | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [showKnown, setShowKnown] = useState(false);
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  const settled = useDebounced(mapping, 250);
  const usable = accounts.filter((a) => !a.archived && setup.accounts.includes(a.kind));

  useEffect(() => {
    if (!open) return;
    setAccount(accountId ?? usable[0]?.id ?? "");
    setFile(null);
    setPreview(null);
    setMapping(null);
    setDraft(null);
    setProblem(null);
    setView("list");
    setShowKnown(false);
  }, [open]);

  useEffect(() => {
    if (!file || !settled || !account) return;
    const id = ++request.current;
    const byId = new Map((categories.data ?? []).map((c) => [c.id, c]));
    setup
      .draft(account, file, settled, byId)
      .then((d) => {
        if (id !== request.current) return;
        setDraft(d);
        setProblem(null);
      })
      .catch((e) => {
        if (id !== request.current) return;
        setDraft(null);
        setProblem(errorMessage(e));
      });
  }, [file, settled, account, categories.data]);

  const pick = async (f: File | undefined) => {
    if (!f) return;
    try {
      const bytes = await readBytes(f);
      const p = await setup.preview(bytes);
      setFile({ name: f.name, bytes });
      setPreview(p);
      setMapping(p.mapping);
      setDraft(null);
      setShowKnown(false);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      if (input.current) input.current.value = "";
    }
  };

  const header = mapping?.header_row ?? null;
  const headerCells = preview && header !== null ? preview.rows[header] : null;
  const width = preview ? Math.max(...preview.rows.map((r) => r.length)) : 0;
  const columnName = (j: number) => headerCells?.[j] || t("Column {n}", { n: j + 1 });
  const roleOptions = [{ value: "", label: t("Not used") }, ...setup.columns.map((c) => ({ value: c.key, label: c.label }))];
  const roleOf = (j: number) => setup.columns.find((c) => mapping?.[c.key] === j)?.key ?? "";
  const assign = (j: number, role: string) => {
    if (!mapping) return;
    const next: Mapping = { ...mapping };
    for (const c of setup.columns) if (next[c.key] === j) next[c.key] = null;
    if (role) next[role] = j;
    setMapping(next);
  };
  const sample = preview ? preview.rows.slice(header === null ? 0 : header + 1, (header === null ? 0 : header + 1) + 8) : [];
  const fresh = draft?.items.filter((i) => !i.duplicate) ?? [];
  const known = draft?.items.filter((i) => i.duplicate) ?? [];

  const run = async () => {
    if (!file || !mapping || !account) return;
    setBusy(true);
    try {
      const source = file;
      let result: Partial<ImportResult> = {};
      onClose();
      await moment.run(
        { title: setup.running },
        () => setup.import(account, source, mapping).then((r) => (result = r)),
        (r) => ({
          title: r.imported ? setup.done(r.imported) : t("Nothing new to import"),
          detail: [
            t("{duplicates} already there, {skipped} skipped", { duplicates: r.duplicates, skipped: r.skipped }),
            r.contracts > 0 && (r.contracts === 1 ? t("1 contract detected") : t("{n} contracts detected", { n: r.contracts })),
            r.transfers > 0 && (r.transfers === 1 ? t("1 transfer linked") : t("{n} transfers linked", { n: r.transfers })),
            r.to_review > 0 && t("{n} to review", { n: r.to_review }),
          ]
            .filter(Boolean)
            .join(", "),
        }),
      );
      dataChanged();
      const warning = mismatch(result.balance ?? null);
      if (warning) toast.warn(warning);
      if (result.to_review) app.go("transactions", { ...(app.route === "transactions" ? app.params : {}), review: "1" });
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
      title={setup.title}
      wide
      footer={
        <>
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} disabled={!preview || !account || (draft !== null && fresh.length === 0)} onClick={run}>
            {t("Import")}
          </Button>
        </>
      }
    >
      <Field label={setup.target}>
        <PickSelect value={account} onChange={setAccount} options={usable.map((a) => ({ value: a.id, label: a.name, color: a.color }))} placeholder={t("Choose…")} />
      </Field>
      <input ref={input} type="file" accept=".csv,.txt,text/csv,text/comma-separated-values,application/vnd.ms-excel" className="hidden" onChange={(e) => pick(e.target.files?.[0])} />
      <button
        type="button"
        onClick={() => input.current?.click()}
        className="flex items-center gap-3 rounded-md border border-dashed border-line px-4 py-4 text-left text-body hover:bg-subtle"
      >
        <FileUp className="size-4 text-muted" />
        <span className="flex flex-col">
          <span className="font-medium">{file ? file.name : t("Choose CSV file")}</span>
          <span className="text-xs text-muted">{setup.hint}</span>
        </span>
      </button>
      {preview && mapping && (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs text-muted">
              {draft ? (
                t("{n} new, {duplicates} already there, {skipped} skipped", { n: fresh.length, duplicates: known.length, skipped: draft.skipped })
              ) : (
                <span className="text-warn">{problem}</span>
              )}
              {draft?.notes?.map((note) => (
                <span key={note} className="block text-warn">
                  {note}
                </span>
              ))}
            </span>
            <Segmented
              items={[
                { value: "list", label: setup.list },
                { value: "table", label: t("Table") },
              ]}
              value={view}
              onChange={setView}
            />
          </div>
          {view === "list" ? (
            <div className="max-h-[50vh] overflow-y-auto rounded-md border border-line">
              {draft && fresh.length === 0 && <p className="px-3 py-4 text-center text-body text-muted">{t("Nothing new in this file.")}</p>}
              <ul>
                {fresh.map((item, i) => (
                  <DraftRow key={i} item={item} />
                ))}
              </ul>
              {known.length > 0 && (
                <>
                  <button type="button" onClick={() => setShowKnown(!showKnown)} className="w-full border-t border-line px-3 py-2 text-left text-xs text-muted hover:text-fg">
                    {showKnown ? t("Hide the ones already there") : t("Show {n} already there", { n: known.length })}
                  </button>
                  {showKnown && (
                    <ul className="border-t border-line">
                      {known.map((item, i) => (
                        <DraftRow key={i} item={item} />
                      ))}
                    </ul>
                  )}
                </>
              )}
            </div>
          ) : (
            <>
              <div className="flex items-center gap-2 text-xs text-muted">
                <span className="shrink-0">{t("Header row")}</span>
                <PickSelect
                  value={header === null ? "" : String(header)}
                  onChange={(v) => setMapping({ ...mapping, header_row: v === "" ? null : Number(v) })}
                  options={[{ value: "", label: t("None") }, ...preview.rows.slice(0, 20).map((r, i) => ({ value: String(i), label: `${i + 1}: ${r.slice(0, 3).join(" · ")}` }))]}
                  className="max-w-72"
                />
              </div>
              <div className="overflow-x-auto rounded-md border border-line">
                <table className="text-xs">
                  <thead>
                    <tr className="border-b border-line bg-subtle">
                      {Array.from({ length: width }, (_, j) => {
                        const role = roleOf(j);
                        return (
                          <th key={j} className="min-w-36 px-1.5 pt-1.5 pb-1 text-left align-top font-normal">
                            <PickSelect value={role} onChange={(v) => assign(j, v)} options={roleOptions} aria-label={columnName(j)} />
                            <span className={cx("mt-1 block truncate px-1", role ? "font-medium text-fg" : "text-muted")}>{columnName(j)}</span>
                          </th>
                        );
                      })}
                    </tr>
                  </thead>
                  <tbody>
                    {sample.map((r, i) => (
                      <tr key={i} className="border-b border-line last:border-0">
                        {Array.from({ length: width }, (_, j) => (
                          <td key={j} className={cx("max-w-48 truncate px-2.5 py-1.5 whitespace-nowrap", roleOf(j) ? "text-fg" : "text-muted/50")}>
                            {r[j] ?? ""}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )}
          <p className="text-xs text-muted">{setup.note}</p>
        </>
      )}
    </Dialog>
  );
}
