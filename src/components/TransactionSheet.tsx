import { useEffect, useId, useState } from "react";
import { api, errorMessage, type Account, type Category, type Contract, type Transaction } from "../lib/api";
import { centsToInput, parseMoney, todayIso } from "../lib/format";
import { t } from "../lib/i18n";
import { categoryOptions } from "../lib/labels";
import { dataChanged } from "../lib/nav";
import { Button, Checkbox, cx, DateInput, Field, Input, PickSelect, Sheet, Textarea, useToast } from "./ui";
import { DeleteButton } from "./DeleteButton";

type Kind = "expense" | "income" | "transfer";

export type TransactionDraft = { new: true; account_id?: string; contract_id?: string; amount_cents?: number; counterparty?: string; category_id?: string };
export type TransactionTarget = Transaction | TransactionDraft | null;

interface Form {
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
  const listId = useId();
  const [base, setBase] = useState<Transaction | null>(null);
  const [form, setForm] = useState<Form>(blank(""));
  const [contracts, setContracts] = useState<Contract[]>([]);
  const [names, setNames] = useState<string[]>([]);
  const [remember, setRemember] = useState(false);
  const [saving, setSaving] = useState(false);
  const open = target !== null;
  const usable = accounts.filter((a) => !a.archived);

  useEffect(() => {
    if (!target) return;
    setRemember(false);
    api.listContracts().then(setContracts).catch(() => setContracts([]));
    api.counterparties().then(setNames).catch(() => setNames([]));
    if ("new" in target) {
      setBase(null);
      setForm({
        ...blank(target.account_id ?? usable[0]?.id ?? ""),
        ...(target.amount_cents ? { kind: target.amount_cents < 0 ? "expense" : "income", amount: centsToInput(Math.abs(target.amount_cents)) } : {}),
        counterparty: target.counterparty ?? "",
        category_id: target.category_id ?? "",
        contract_id: target.contract_id ?? "",
      });
      return;
    }
    const load = async () => {
      const tx = target.transfer_peer_id && target.amount_cents > 0 ? await api.getTransaction(target.transfer_peer_id) : target;
      setBase(tx);
      setForm(fromTransaction(tx));
    };
    load().catch((e) => toast.error(errorMessage(e)));
  }, [target]);

  const set = <K extends keyof Form>(key: K, value: Form[K]) => setForm((f) => ({ ...f, [key]: value }));
  const kinds = form.kind === "transfer" ? (["transfer"] as const) : form.kind === "expense" ? (["expense", "transfer"] as const) : (["income", "transfer"] as const);

  const save = async () => {
    const cents = parseMoney(form.amount);
    if (!cents) return toast.error(t("Enter an amount"));
    if (form.kind === "transfer" && !form.transfer_account_id) return toast.error(t("Choose the target account"));
    const signed = form.kind === "income" ? Math.abs(cents) : -Math.abs(cents);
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
      });
      if (remember && form.counterparty.trim() && form.category_id) {
        await api
          .saveRule({
          name: form.counterparty.trim(),
          enabled: true,
          match_counterparty: form.counterparty.trim(),
          match_purpose: null,
          match_iban: null,
          match_account_id: null,
          direction: signed < 0 ? "out" : "in",
          min_cents: null,
          max_cents: null,
          set_category_id: form.category_id || null,
          set_contract_id: null,
        })
          .catch((e) => toast.error(errorMessage(e)));
      }
      toast.success(base ? t("Transaction saved") : t("Transaction added"));
      dataChanged();
      if (!base && !saved.transfer_peer_id) {
        setForm((f) => ({ ...blank(f.account_id), date: f.date }));
        setRemember(false);
        return;
      }
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Sheet
      open={open}
      onClose={onClose}
      title={base ? (base.counterparty ?? t("Transaction")) : t("New transaction")}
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
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          <Field label={t("Type")} className="col-span-2 sm:col-span-1">
            <PickSelect
              options={[
                { value: "expense", label: t("Expense") },
                { value: "income", label: t("Income") },
                { value: "transfer", label: t("Transfer") },
              ]}
              value={form.kind}
              onChange={(v) => {
                const k = v as Kind;
                setForm((f) => ({ ...f, kind: k, category_id: k === "transfer" ? "transfer" : f.category_id === "transfer" ? "" : f.category_id }));
              }}
            />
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
          {form.kind === "transfer" && (
            <Field label={t("To account")}>
              <PickSelect
                value={form.transfer_account_id}
                onChange={(v) => set("transfer_account_id", v)}
                placeholder={t("Choose…")}
                options={usable.filter((a) => a.id !== form.account_id).map((a) => ({ value: a.id, label: a.name, color: a.color }))}
              />
            </Field>
          )}
        </div>
        <Field label={form.kind === "income" ? t("From") : t("Recipient")}>
          <Input list={listId} value={form.counterparty} onChange={(e) => set("counterparty", e.target.value)} />
          <datalist id={listId}>
            {names.map((n) => (
              <option key={n} value={n} />
            ))}
          </datalist>
        </Field>
        <Field label={t("Category")}>
          <PickSelect value={form.category_id} onChange={(v) => set("category_id", v)} options={categoryOptions(categories, [...kinds], t("Uncategorized"))} />
        </Field>
        <Field label={t("Purpose")}>
          <Textarea rows={2} value={form.purpose} onChange={(e) => set("purpose", e.target.value)} />
        </Field>
        {form.kind !== "transfer" && contracts.length > 0 && (
          <Field label={t("Contract")}>
            <PickSelect
              value={form.contract_id}
              onChange={(v) => set("contract_id", v)}
              options={[{ value: "", label: t("None") }, ...contracts.map((c) => ({ value: c.id, label: c.name, description: c.match_counterparty }))]}
            />
          </Field>
        )}
        {form.kind !== "transfer" && form.counterparty.trim() && form.category_id && (
          <label className="flex items-center gap-2 text-body">
            <Checkbox checked={remember} onChange={setRemember} />
            {t("Do the same for future transactions from {name}", { name: form.counterparty.trim() })}
          </label>
        )}
      </div>
    </Sheet>
  );
}
