import { useEffect, useRef, useState, type ReactNode } from "react";
import { FileUp } from "lucide-react";
import { api, errorMessage, type Account, type BalanceCheck, type Category, type CsvMapping, type ImportPreview, type ImportResult, type SkippedRow, type TradeMapping } from "../lib/api";
import { t } from "../lib/i18n";
import { dataChanged, useApp, useDataChanged } from "../lib/nav";
import { useDebounced, useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { date, money } from "../lib/format";
import { translated, TRADE_KINDS } from "../lib/labels";
import { price, quantity } from "../lib/units";
import { Amount, Badge, Button, CategoryBadge, CategoryDot, cx, Dialog, Field, PickSelect, Segmented, useToast } from "./ui";
import { useMoment } from "./ActionMoment";

type Mapping = { header_row: number | null } & Record<string, string | number | null>;
type Picked = { name: string; bytes: number[] };
type Preview = { rows: string[][] };
type Item = { date: string; title: string; detail: ReactNode; cents: number; color: string | null; duplicate: boolean };
type Draft = { items: Item[]; skipped: SkippedRow[]; notes?: string[] };
type Key = "transactions" | "trades";
type View = Key | "skipped" | "table";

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
    target: t("Into account"),
    list: t("Transactions"),
    running: t("Importing transactions…"),
    done: (n: number) => (n === 1 ? t("1 transaction imported") : t("{n} transactions imported", { n })),
    accounts: ["checking", "savings", "credit_card", "cash", "depot"],
    columns: [
      { key: "date_col", label: t("Booking date") },
      { key: "amount_col", label: t("Amount") },
      { key: "debit_col", label: t("Debit") },
      { key: "credit_col", label: t("Credit") },
      { key: "counterparty_col", label: t("Recipient / sender") },
      { key: "recipient_col", label: t("Recipient") },
      { key: "sender_col", label: t("Sender") },
      { key: "purpose_col", label: t("Purpose") },
      { key: "iban_col", label: "IBAN" },
      { key: "value_date_col", label: t("Value date") },
      { key: "currency_col", label: t("Currency") },
      { key: "balance_col", label: t("Balance") },
    ],
    draft: async (account: string, file: Picked, mapping: Mapping, categories: Map<string, Category>): Promise<Draft> => {
      const d = await api.csvDraft(account, file.bytes, mapping as CsvMapping);
      return {
        skipped: d.skipped_rows,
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
    target: t("Into depot"),
    list: t("Orders"),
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
    draft: async (account: string, file: Picked, mapping: Mapping): Promise<Draft> => {
      const d = await api.tradeCsvDraft(account, file.bytes, mapping as TradeMapping);
      return {
        skipped: d.skipped_rows,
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

const KEYS: Key[] = ["transactions", "trades"];
const CASH = ["checking", "savings", "credit_card", "cash"];
const OPEN = "midas-import";
const REMEMBERED = "import.targets.";

export function openImport() {
  window.dispatchEvent(new Event(OPEN));
}

const signature = (preview: ImportPreview) => {
  const header = preview.bookings?.header_row ?? preview.orders?.header_row;
  return preview.format ?? (header != null ? (preview.rows[header] ?? []).join("|") : "");
};

function remembered(preview: ImportPreview): Partial<Record<Key, string>> {
  try {
    return JSON.parse(localStorage.getItem(REMEMBERED + signature(preview)) ?? "{}");
  } catch {
    return {};
  }
}

function remember(preview: ImportPreview, targets: Partial<Record<Key, string>>) {
  try {
    localStorage.setItem(REMEMBERED + signature(preview), JSON.stringify(targets));
  } catch {
    return;
  }
}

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

function DraftList({ draft }: { draft: Draft | null }) {
  const [showKnown, setShowKnown] = useState(false);
  const fresh = draft?.items.filter((i) => !i.duplicate) ?? [];
  const known = draft?.items.filter((i) => i.duplicate) ?? [];
  return (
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
  );
}

function SkippedList({ rows }: { rows: SkippedRow[] }) {
  return (
    <ul className="max-h-[50vh] overflow-y-auto rounded-md border border-line">
      {rows.map((r) => (
        <li key={r.row} className="flex flex-col gap-0.5 border-b border-line px-3 py-2 last:border-0">
          <span className="flex items-baseline gap-2 text-body">
            <span className="shrink-0 text-xs text-muted tabular-nums">{t("Row {n}", { n: r.row })}</span>
            <span className="min-w-0">{r.reason}</span>
          </span>
          <span className="truncate text-xs text-muted">{r.text}</span>
        </li>
      ))}
    </ul>
  );
}

function MappingTable({
  preview,
  mapping,
  columns,
  onChange,
}: {
  preview: Preview;
  mapping: Mapping;
  columns: { key: string; label: string }[];
  onChange: (m: Mapping) => void;
}) {
  const header = mapping.header_row ?? null;
  const headerCells = header !== null ? preview.rows[header] : null;
  const width = Math.max(...preview.rows.map((r) => r.length));
  const columnName = (j: number) => headerCells?.[j] || t("Column {n}", { n: j + 1 });
  const roleOptions = [{ value: "", label: t("Not used") }, ...columns.map((c) => ({ value: c.key, label: c.label }))];
  const roleOf = (j: number) => columns.find((c) => mapping[c.key] === j)?.key ?? "";
  const assign = (j: number, role: string) => {
    const next: Mapping = { ...mapping };
    for (const c of columns) if (next[c.key] === j) next[c.key] = null;
    if (role) next[role] = j;
    onChange(next);
  };
  const first = header === null ? 0 : header + 1;
  const sample = preview.rows.slice(first, first + 8);
  return (
    <>
      <div className="flex items-center gap-2 text-xs text-muted">
        <span className="shrink-0">{t("Header row")}</span>
        <PickSelect
          value={header === null ? "" : String(header)}
          onChange={(v) => onChange({ ...mapping, header_row: v === "" ? null : Number(v) })}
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
  );
}

type Tile = { value: View; label: string; count?: number | null; unit?: string; text?: string; detail: string | null };

function TileButton({ tile, selected, onClick }: { tile: Tile; selected: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onClick}
      className={cx("flex min-w-0 flex-col items-start rounded-md border px-3 py-2 text-left", selected ? "raised border-fg/20 bg-subtle" : "border-line hover:bg-subtle")}
    >
      <span className="text-xs text-muted">{tile.label}</span>
      <span className="flex h-7 items-baseline gap-1.5">
        {tile.text ? (
          <span className="text-body font-medium leading-7">{tile.text}</span>
        ) : tile.count == null ? (
          <span className="inline-block h-4 w-8 animate-pulse self-center rounded bg-hover" />
        ) : (
          <>
            <span className={cx("tabular text-lg font-semibold leading-7", tile.count === 0 && "text-muted")}>{tile.count}</span>
            {tile.unit && <span className="text-xs text-muted">{tile.unit}</span>}
          </>
        )}
      </span>
      {tile.detail && <span className="truncate text-xs text-muted">{tile.detail}</span>}
    </button>
  );
}

export function ImportHost() {
  const [open, setOpen] = useState(false);
  const accounts = useQuery(queries.accounts());
  useDataChanged(accounts.reload);
  useEffect(() => {
    const show = () => setOpen(true);
    window.addEventListener(OPEN, show);
    return () => window.removeEventListener(OPEN, show);
  }, []);
  return <ImportDialog open={open} onClose={() => setOpen(false)} accounts={accounts.data ?? []} />;
}

export function ImportDialog({ open, onClose, accounts }: { open: boolean; onClose: () => void; accounts: Account[] }) {
  const toast = useToast();
  const moment = useMoment();
  const app = useApp();
  const input = useRef<HTMLInputElement>(null);
  const categories = useQuery(queries.categories());
  const [file, setFile] = useState<Picked | null>(null);
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [targets, setTargets] = useState<Partial<Record<Key, string>>>({});
  const [mappings, setMappings] = useState<Partial<Record<Key, Mapping>>>({});
  const [drafts, setDrafts] = useState<Partial<Record<Key, Draft>>>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [view, setView] = useState<View>("transactions");
  const [tablePart, setTablePart] = useState<Key>("transactions");
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  const settled = useDebounced(mappings, 250);
  const usable = (key: Key) => accounts.filter((a) => !a.archived && MODES[key].accounts.includes(a.kind));
  const parts = KEYS.filter((key) => mappings[key]);
  const active = parts.filter((key) => targets[key]);

  useEffect(() => {
    if (!open) return;
    setFile(null);
    setPreview(null);
    setTargets({});
    setMappings({});
    setDrafts({});
    setProblem(null);
  }, [open]);

  useEffect(() => {
    if (!file) return;
    const id = ++request.current;
    const byId = new Map((categories.data ?? []).map((c) => [c.id, c]));
    Promise.all(
      active.map(async (key) => {
        const mapping = settled[key];
        return [key, mapping ? await MODES[key].draft(targets[key]!, file, mapping, byId) : undefined] as const;
      }),
    )
      .then((done) => {
        if (id !== request.current) return;
        setDrafts(Object.fromEntries(done.filter(([, d]) => d)));
        setProblem(null);
      })
      .catch((e) => {
        if (id !== request.current) return;
        setDrafts({});
        setProblem(errorMessage(e));
      });
  }, [file, settled, targets, categories.data]);

  const pick = async (f: File | undefined) => {
    if (!f) return;
    try {
      const bytes = await readBytes(f);
      const next = await api.importPreview(bytes);
      const found: Partial<Record<Key, Mapping>> = {};
      if (next.bookings) found.transactions = next.bookings as unknown as Mapping;
      if (next.orders) found.trades = next.orders as unknown as Mapping;
      const known = remembered(next);
      const valid = (key: Key, id: string | undefined) => (id !== undefined && (id === "" || usable(key).some((a) => a.id === id)) ? id : undefined);
      const depots = usable("trades");
      const depot = found.trades ? (valid("trades", known.trades) ?? (depots.length === 1 ? depots[0].id : "")) : undefined;
      const institution = accounts.find((a) => a.id === depot)?.institution;
      const cash = usable("transactions").filter((a) => CASH.includes(a.kind));
      const bookings = found.transactions
        ? (valid("transactions", known.transactions) ??
          (found.trades ? (cash.find((a) => institution && a.institution === institution)?.id ?? "") : (cash[0]?.id ?? usable("transactions")[0]?.id ?? "")))
        : undefined;
      const first = KEYS.find((key) => found[key]) ?? "transactions";
      setFile({ name: f.name, bytes });
      setPreview(next);
      setMappings(found);
      setTargets({ transactions: bookings, trades: depot });
      setDrafts({});
      setView(first);
      setTablePart(first);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      if (input.current) input.current.value = "";
    }
  };

  const fresh = (key: Key) => drafts[key]?.items.filter((i) => !i.duplicate).length ?? 0;
  const known = (key: Key) => drafts[key]?.items.filter((i) => i.duplicate).length ?? 0;
  const loaded = active.length > 0 && active.every((key) => drafts[key]);
  const lists = active.map((key) => drafts[key]?.skipped ?? []);
  const skipped = lists.length < 2 ? (lists[0] ?? []) : lists[0].filter((r) => lists[1].some((s) => s.row === r.row));
  const nothingNew = loaded && active.every((key) => fresh(key) === 0);
  const tableMapping = mappings[tablePart];

  const run = async () => {
    if (!file || !preview || !active.length) return;
    setBusy(true);
    try {
      const source = file;
      const plan = active.map((key) => ({ key, account: targets[key]!, mapping: mappings[key]! }));
      const skippedCount = skipped.length;
      remember(preview, targets);
      let results: { key: Key; result: ImportResult }[] = [];
      onClose();
      await moment.run(
        { title: t("Importing…") },
        async () => {
          results = [];
          for (const step of plan) results.push({ key: step.key, result: await MODES[step.key].import(step.account, source, step.mapping) });
          return results;
        },
        (done) => {
          const sum = (of: (r: ImportResult) => number) => done.reduce((n, d) => n + of(d.result), 0);
          const imported = done.filter((d) => d.result.imported > 0).map((d) => MODES[d.key].done(d.result.imported));
          const contracts = sum((r) => r.contracts);
          const transfers = sum((r) => r.transfers);
          const review = Math.max(0, ...done.map((d) => d.result.to_review));
          return {
            title: imported.length ? imported.join(", ") : t("Nothing new to import"),
            detail: [
              t("{duplicates} already there, {skipped} skipped", { duplicates: sum((r) => r.duplicates), skipped: skippedCount }),
              contracts > 0 && (contracts === 1 ? t("1 contract detected") : t("{n} contracts detected", { n: contracts })),
              transfers > 0 && (transfers === 1 ? t("1 transfer linked") : t("{n} transfers linked", { n: transfers })),
              review > 0 && t("{n} to review", { n: review }),
            ]
              .filter(Boolean)
              .join(", "),
          };
        },
      );
      dataChanged();
      const cash = results.find((r) => r.key === "transactions")?.result;
      const warning = mismatch(cash?.balance ?? null);
      if (warning) toast.warn(warning);
      if (cash?.to_review) app.go("transactions", { ...(app.route === "transactions" ? app.params : {}), review: "1" });
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const tiles: Tile[] = [
    ...active.map((key) => ({
      value: key,
      label: MODES[key].list,
      count: loaded ? fresh(key) : null,
      unit: t("new"),
      detail: loaded && known(key) > 0 ? t("{n} already there", { n: known(key) }) : null,
    })),
    ...(skipped.length ? [{ value: "skipped" as const, label: t("Skipped"), count: skipped.length, detail: null }] : []),
    ...(preview && !preview.format ? [{ value: "table" as const, label: t("Columns"), text: t("Assign"), detail: null }] : []),
  ];
  const shown: View = tiles.some((v) => v.value === view) ? view : (tiles[0]?.value ?? "table");
  const warnings = [problem, ...active.flatMap((key) => drafts[key]?.notes ?? [])].filter((n): n is string => Boolean(n));

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("Import")}
      wide
      footer={
        <>
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" loading={busy} disabled={!active.length || nothingNew} onClick={run}>
            {t("Import")}
          </Button>
        </>
      }
    >
      <input ref={input} type="file" accept=".csv,.txt,text/csv,text/comma-separated-values,application/vnd.ms-excel" className="hidden" onChange={(e) => pick(e.target.files?.[0])} />
      <button
        type="button"
        onClick={() => input.current?.click()}
        className="flex items-center gap-3 rounded-md border border-dashed border-line px-4 py-4 text-left text-body hover:bg-subtle"
      >
        <FileUp className="size-4 text-muted" />
        <span className="flex flex-col">
          <span className="font-medium">{file ? file.name : t("Choose CSV file")}</span>
          <span className="text-xs text-muted">
            {preview?.format ? t("Recognised as an export from {format}", { format: preview.format }) : t("Export from online banking or your broker.")}
          </span>
        </span>
      </button>
      {preview && (
        <>
          <div className={cx("grid gap-4", parts.length > 1 && "md:grid-cols-2")}>
            {parts.map((key) => (
              <Field key={key} label={MODES[key].target}>
                <PickSelect
                  value={targets[key] ?? ""}
                  onChange={(id) => setTargets({ ...targets, [key]: id })}
                  options={[{ value: "", label: t("Don't import") }, ...usable(key).map((a) => ({ value: a.id, label: a.name, color: a.color }))]}
                />
              </Field>
            ))}
          </div>
          {tiles.length > 0 && (
            <div className="grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-2">
              {tiles.map((tile) => (
                <TileButton key={tile.value} tile={tile} selected={shown === tile.value} onClick={() => setView(tile.value)} />
              ))}
            </div>
          )}
          {warnings.map((w) => (
            <p key={w} className="text-xs text-warn">
              {w}
            </p>
          ))}
          {shown === "table" ? (
            tableMapping && (
              <>
                {parts.length > 1 && <Segmented items={parts.map((k) => ({ value: k, label: MODES[k].list }))} value={tablePart} onChange={setTablePart} />}
                <MappingTable preview={preview} mapping={tableMapping} columns={MODES[tablePart].columns} onChange={(m) => setMappings({ ...mappings, [tablePart]: m })} />
              </>
            )
          ) : shown === "skipped" ? (
            <SkippedList rows={skipped} />
          ) : (
            <DraftList key={shown} draft={drafts[shown] ?? null} />
          )}
        </>
      )}
    </Dialog>
  );
}
