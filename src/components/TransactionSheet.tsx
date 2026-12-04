import { useEffect, useId, useRef, useState } from "react";
import { Plus, RotateCcw, Unlink } from "lucide-react";
import { api, canResetTransaction, errorMessage, type Account, type Category, type Contract, type Transaction } from "../lib/api";
import { centsToInput, date, money, parseMoney, todayIso } from "../lib/format";
import { t } from "../lib/i18n";
import { categoryOptions } from "../lib/labels";
import { dataChanged, useApp } from "../lib/nav";
import { Amount, Button, cx, DateInput, Field, IconButton, Input, PickSelect, Sheet, Textarea, useToast } from "./ui";
import { DeleteButton } from "./DeleteButton";

type Kind = "expense" | "income" | "transfer";

export type TransactionDraft = { new: true; account_id?: string; contract_id?: string; amount_cents?: number; counterparty?: string; category_id?: string };
export type TransactionTarget = Transaction | TransactionDraft | null;

interface Form {
  name: string;
  kind: Kind;
  amount: string;
  date: string;
  value_date: string;
  account_id: string;
  transfer_account_id: string;
  counterparty: string;
  iban: string;
  purpose: string;
  note: string;
  category_id: string;
  contract_id: string;
  pending: boolean;
}

function fromTransaction(tx: Transaction): Form {
  return {
    name: tx.name ?? "",
    kind: tx.transfer_peer_id ? "transfer" : tx.amount_cents < 0 ? "expense" : "income",
    amount: centsToInput(Math.abs(tx.amount_cents)),
    date: tx.date,
    value_date: tx.value_date ?? "",
    account_id: tx.account_id,
    transfer_account_id: tx.transfer_account_id ?? "",
    counterparty: tx.counterparty ?? "",
    iban: tx.counterparty_iban ?? "",
    purpose: tx.purpose ?? "",
    note: tx.note ?? "",
    category_id: tx.category_id ?? "",
    contract_id: tx.contract_id ?? "",
    pending: tx.status === "pending",
  };
}

function blank(accountId: string): Form {
  return {
    name: "",
    kind: "expense",
    amount: "",
    date: todayIso(),
    value_date: "",
    account_id: accountId,
    transfer_account_id: "",
    counterparty: "",
    iban: "",
    purpose: "",
    note: "",
    category_id: "",
    contract_id: "",
    pending: false,
  };
}

function BankData({ tx, kind }: { tx: Transaction; kind: Kind }) {
  const rows = [
    { label: kind === "income" ? t("From") : t("Recipient"), value: tx.counterparty },
    { label: "IBAN", value: tx.counterparty_iban },
    { label: t("Purpose"), value: tx.purpose },
  ].filter((r) => r.value);
  return (
    <section className="flex flex-col gap-3 rounded-lg bg-subtle px-3.5 py-3 touch:rounded-xl" aria-label={t("From the import")}>
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col">
          <span className="text-xs text-muted">{t("From the import")}</span>
          <span className="truncate text-body">{tx.account_name}</span>
        </div>
        <div className="flex shrink-0 flex-col items-end">
          <Amount cents={tx.amount_cents} currency={tx.currency} className="text-title font-semibold" />
          <span className="text-xs text-muted">{date(tx.date)}</span>
        </div>
      </div>
      {rows.length > 0 && (
        <dl className="flex flex-col gap-2 border-t border-line pt-3">
          {rows.map((r) => (
            <div key={r.label} className="flex flex-col">
              <dt className="text-xs text-muted">{r.label}</dt>
              <dd data-selectable className="text-body wrap-anywhere">
                {r.value}
              </dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}

export function TransactionSheet({
  target,
  accounts,
  categories,
  onClose,
}: {
  target: TransactionTarget;
  accounts: Account[];
  categories: Category[];
  onClose: () => void;
}) {
  const toast = useToast();
  const { go } = useApp();
  const listId = useId();
  const [base, setBase] = useState<Transaction | null>(null);
  const [peer, setPeer] = useState<Transaction | null>(null);
  const [candidates, setCandidates] = useState<Transaction[]>([]);
  const [transferPeer, setTransferPeer] = useState<Transaction | null>(null);
  const [transferCandidates, setTransferCandidates] = useState<Transaction[]>([]);
  const [form, setForm] = useState<Form>(blank(""));
  const [contracts, setContracts] = useState<Contract[]>([]);
  const [names, setNames] = useState<string[]>([]);
  const [saving, setSaving] = useState(false);
  const open = target !== null;
  const usable = accounts.filter((a) => !a.archived);
  const bank = Boolean(base?.imported);
  const incoming = bank && form.kind === "transfer" && (base?.amount_cents ?? 0) > 0;

  const loads = useRef(0);
  const show = async (tx: Transaction) => {
    const id = ++loads.current;
    const refund = tx.amount_cents > 0;
    const [linked, page, other, others] = await Promise.all([
      tx.refund_peer_id ? api.getTransaction(tx.refund_peer_id) : Promise.resolve(null),
      api.listTransactions({ kinds: [refund ? "out" : "in"], account_ids: [tx.account_id], ...(refund ? { to: tx.date } : { from: tx.date }), limit: 1000 }),
      tx.transfer_peer_id ? api.getTransaction(tx.transfer_peer_id) : Promise.resolve(null),
      tx.transfer_peer_id || tx.refund_peer_id ? Promise.resolve([]) : api.transferCandidates(tx.id),
    ]);
    if (id !== loads.current) return;
    const size = Math.abs(tx.amount_cents);
    setBase(tx);
    setForm(fromTransaction(tx));
    setPeer(linked);
    setTransferPeer(other);
    setTransferCandidates(others);
    setCandidates(
      page.items.filter(
        (i) => i.id !== tx.id && !i.refund_peer_id && i.currency === tx.currency && (refund ? Math.abs(i.amount_cents) >= size : Math.abs(i.amount_cents) <= size),
      ),
    );
  };
  const reload = async (id: string) => show(await api.getTransaction(id));

  useEffect(() => {
    if (!target) return;
    api.listContracts().then(setContracts).catch(() => setContracts([]));
    api.counterparties().then(setNames).catch(() => setNames([]));
    if ("new" in target) {
      loads.current++;
      setBase(null);
      setPeer(null);
      setCandidates([]);
      setTransferPeer(null);
      setTransferCandidates([]);
      setForm({
        ...blank(target.account_id ?? usable[0]?.id ?? ""),
        ...(target.amount_cents ? { kind: target.amount_cents < 0 ? "expense" : "income", amount: centsToInput(Math.abs(target.amount_cents)) } : {}),
        counterparty: target.counterparty ?? "",
        category_id: target.category_id ?? "",
        contract_id: target.contract_id ?? "",
      });
      return;
    }
    const peerFirst = target.transfer_peer_id && target.mirror;
    const start = peerFirst ? reload(target.transfer_peer_id!) : show(target);
    start.catch((e) => toast.error(errorMessage(e)));
  }, [target]);

  const set = <K extends keyof Form>(key: K, value: Form[K]) => setForm((f) => ({ ...f, [key]: value }));
  const kinds = form.kind === "transfer" ? (["transfer"] as const) : form.kind === "expense" ? (["expense", "transfer"] as const) : (["income", "transfer"] as const);

  const act = async (action: Promise<unknown>, done: string) => {
    if (!base) return;
    try {
      await action;
      await reload(base.id);
      dataChanged();
      toast.success(done);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const linkRefund = (id: string) => base && act(api.linkRefunds(base.id, id), t("Refund linked"));
  const unlinkRefund = () => base && act(api.unlinkRefund(base.id), t("Refund unlinked"));
  const linkTransfer = (id: string) => base && act(api.linkTransfers(base.id, id), t("Transfer linked"));
  const unlinkTransfer = () => base && act(api.unlinkTransfer(base.id), t("Transfer unlinked"));
  const reset = () => base && act(api.resetTransaction(base.id), t("Reset to import state"));

  const save = async () => {
    const cents = parseMoney(form.amount);
    if (!cents) return toast.error(t("Enter an amount"));
    if (form.kind === "transfer" && !form.transfer_account_id) return toast.error(t("Choose the target account"));
    const signed = bank && base ? base.amount_cents : form.kind === "income" ? Math.abs(cents) : -Math.abs(cents);
    setSaving(true);
    try {
      const saved = await api.saveTransaction({
        id: base?.id ?? null,
        account_id: form.account_id,
        date: form.date,
        value_date: form.value_date || null,
        amount_cents: signed,
        counterparty: form.counterparty || null,
        counterparty_iban: form.iban || null,
        purpose: form.purpose || null,
        note: form.note || null,
        category_id: form.category_id || null,
        contract_id: form.contract_id || null,
        status: form.pending ? "pending" : "booked",
        transfer_account_id: form.kind === "transfer" ? form.transfer_account_id : null,
        name: form.kind === "transfer" ? null : form.name.trim() || null,
      });
      const label = saved.name ?? saved.counterparty ?? "";
      if (saved.renamed > 0) toast.success(t("Saved. {n} more renamed to {name}", { n: saved.renamed, name: label }));
      if (saved.learned > 0) toast.success(t("Saved. {n} more from {name} sorted the same way", { n: saved.learned, name: label }));
      if (!saved.renamed && !saved.learned) toast.success(base ? t("Transaction saved") : t("Transaction added"));
      dataChanged();
      if (!base && !saved.transfer_peer_id) {
        setForm((f) => ({ ...blank(f.account_id), date: f.date }));
        return;
      }
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const typePicker = (
    <PickSelect
      options={[
        { value: "expense", label: t("Expense") },
        { value: "income", label: t("Income") },
        { value: "transfer", label: t("Transfer") },
      ].filter((o) => !bank || !base || o.value === "transfer" || o.value === (base.amount_cents < 0 ? "expense" : "income"))}
      value={form.kind}
      onChange={(v) => {
        const k = v as Kind;
        setForm((f) => ({ ...f, kind: k, category_id: k === "transfer" ? "transfer" : f.category_id === "transfer" ? "" : f.category_id }));
      }}
    />
  );
  const targetPicker = (
    <PickSelect
      value={form.transfer_account_id}
      onChange={(v) => set("transfer_account_id", v)}
      placeholder={t("Choose…")}
      options={usable.filter((a) => a.id !== form.account_id).map((a) => ({ value: a.id, label: a.name, color: a.color }))}
    />
  );

  return (
    <Sheet
      open={open}
      onClose={onClose}
      title={base ? (base.name ?? base.counterparty ?? t("Transaction")) : t("New transaction")}
      footer={
        <>
          {base && (
            <div className="mr-auto">
              <DeleteButton
                onConfirm={async () => {
                  await api.deleteTransactions([base.id]);
                  dataChanged();
                  onClose();
                }}
              />
            </div>
          )}
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" loading={saving} onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {bank && base && <BankData tx={base} kind={base.amount_cents < 0 ? "expense" : "income"} />}
        {base && form.kind !== "transfer" && (
          <Field label={t("Name")}>
            <Input value={form.name} onChange={(e) => set("name", e.target.value)} placeholder={base.counterparty ?? base.purpose ?? ""} />
          </Field>
        )}
        {bank ? (
          <div className={cx("grid grid-cols-1 gap-3", form.kind === "transfer" && "sm:grid-cols-2")}>
            <Field label={t("Type")}>{typePicker}</Field>
            {form.kind === "transfer" && <Field label={incoming ? t("From account") : t("To account")}>{targetPicker}</Field>}
          </div>
        ) : (
          <>
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
              <Field label={t("Type")} className="col-span-2 sm:col-span-1">
                {typePicker}
              </Field>
              <Field label={t("Amount")}>
                <Input autoFocus inputMode="decimal" value={form.amount} onChange={(e) => set("amount", e.target.value)} placeholder="0,00" className="tabular text-right" />
              </Field>
              <Field label={t("Date")}>
                <DateInput value={form.date} onChange={(v) => set("date", v)} />
              </Field>
            </div>
            <div className={cx("grid grid-cols-1 gap-3", form.kind === "transfer" && "sm:grid-cols-2")}>
              <Field label={form.kind === "transfer" ? t("From account") : t("Account")}>
                <PickSelect value={form.account_id} onChange={(v) => set("account_id", v)} options={usable.map((a) => ({ value: a.id, label: a.name, color: a.color }))} />
              </Field>
              {form.kind === "transfer" && <Field label={t("To account")}>{targetPicker}</Field>}
            </div>
            <Field label={form.kind === "income" ? t("From") : t("Recipient")}>
              <Input list={listId} value={form.counterparty} onChange={(e) => set("counterparty", e.target.value)} />
              <datalist id={listId}>
                {names.map((n) => (
                  <option key={n} value={n} />
                ))}
              </datalist>
            </Field>
          </>
        )}
        <Field label={t("Category")}>
          <PickSelect value={form.category_id} onChange={(v) => set("category_id", v)} options={categoryOptions(categories, [...kinds], t("Uncategorized"))} />
        </Field>
        {base && transferPeer && !transferPeer.mirror && (
          <div className="flex flex-col gap-1">
            <span className="text-xs font-medium text-muted">{t("Linked transfer")}</span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                className="flex min-w-0 flex-1 items-center gap-2 rounded-md border border-line px-3 py-2 text-left text-body hover:bg-subtle"
                onClick={() => show(transferPeer).catch((e) => toast.error(errorMessage(e)))}
              >
                <span className="min-w-0 flex-1 truncate">{`${date(transferPeer.date)} - ${transferPeer.account_name}`}</span>
                <Amount cents={transferPeer.amount_cents} currency={transferPeer.currency} className="shrink-0 text-muted" />
              </button>
              <IconButton label={t("Unlink transfer")} onClick={unlinkTransfer}>
                <Unlink className="size-4" />
              </IconButton>
            </div>
          </div>
        )}
        {base && !base.transfer_peer_id && transferCandidates.length > 0 && (
          <PickSelect
            aria-label={t("Link existing booking…")}
            value=""
            placeholder={t("Link existing booking…")}
            options={transferCandidates.map((c) => ({
              value: c.id,
              label: c.name ?? c.counterparty ?? c.purpose ?? t("Transaction"),
              description: `${c.account_name} · ${date(c.date)}`,
              trailing: money(c.amount_cents, c.currency, { sign: true }),
              color: c.account_color,
            }))}
            onChange={linkTransfer}
          />
        )}
        {base && !base.transfer_peer_id && (
          <div className="flex flex-col gap-1">
            <span className="text-xs font-medium text-muted">{t("Linked refund")}</span>
            {peer && (
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  className="flex min-w-0 flex-1 items-center gap-2 rounded-md border border-line px-3 py-2 text-left text-body hover:bg-subtle"
                  onClick={() => show(peer).catch((e) => toast.error(errorMessage(e)))}
                >
                  <RotateCcw className="size-4 shrink-0 text-muted" />
                  <span className="min-w-0 flex-1 truncate">{`${date(peer.date)} - ${peer.name ?? peer.counterparty ?? peer.purpose ?? t("Transaction")}`}</span>
                  <Amount cents={peer.amount_cents} currency={peer.currency} className="shrink-0 text-muted" />
                </button>
                <IconButton label={t("Unlink refund")} onClick={unlinkRefund}>
                  <Unlink className="size-4" />
                </IconButton>
              </div>
            )}
            <PickSelect
              aria-label={t("Link refund…")}
              value=""
              placeholder={t("Link refund…")}
              options={candidates.map((c) => ({
                value: c.id,
                label: c.name ?? c.counterparty ?? c.purpose ?? t("Transaction"),
                description: date(c.date),
                trailing: money(c.amount_cents, c.currency, { sign: true }),
                color: c.category_color,
              }))}
              onChange={linkRefund}
            />
          </div>
        )}
        {!bank && (
          <Field label={t("Purpose")}>
            <Textarea rows={2} value={form.purpose} onChange={(e) => set("purpose", e.target.value)} />
          </Field>
        )}
        {form.kind !== "transfer" && (
          <Field label={t("Contract")}>
            <PickSelect
              value={form.contract_id}
              onChange={(v) => {
                if (v !== "__new__") return set("contract_id", v);
                const cents = parseMoney(form.amount) ?? 0;
                const draft = {
                  name: base?.name || form.counterparty || form.purpose || t("New contract"),
                  match_counterparty: form.counterparty || null,
                  amount_cents: form.kind === "income" ? Math.abs(cents) : -Math.abs(cents),
                  account_id: form.account_id || null,
                  category_id: form.category_id || null,
                  first_due: form.date || todayIso(),
                  note: form.purpose || null,
                };
                onClose();
                go("contracts", { new: "1", draft: JSON.stringify(draft) });
              }}
              options={[
                { value: "", label: t("None") },
                { value: "__new__", label: t("New contract"), icon: <Plus className="size-5 shrink-0 text-muted" /> },
                ...contracts.map((c) => ({ value: c.id, label: c.name, description: c.match_counterparty })),
              ]}
            />
          </Field>
        )}
        {base && canResetTransaction(base) && (
          <Button variant="secondary" size="sm" icon={<RotateCcw className="size-3.5" />} onClick={reset} className="self-start">
            {t("Reset to import state")}
          </Button>
        )}
      </div>
    </Sheet>
  );
}
