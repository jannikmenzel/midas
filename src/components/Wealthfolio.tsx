import { useEffect, useRef, useState, type ReactNode } from "react";
import { RefreshCw } from "lucide-react";
import { api, errorMessage, type AccountKind, type WealthfolioAccount, type WealthfolioInfo, type WealthfolioSync } from "../lib/api";
import { date, isToday, money, relativeTime } from "../lib/format";
import { useQuery } from "../lib/hooks";
import { t } from "../lib/i18n";
import { COLORS } from "../lib/labels";
import { dataChanged, useDataChanged } from "../lib/nav";
import { isTouch } from "../lib/platform";
import { queries } from "../lib/queries";
import { afterFirstSync } from "../lib/sync";
import { DeleteButton } from "./DeleteButton";
import { setSyncStatus } from "./SyncStatus";
import { Badge, Button, Card, ErrorNote, Field, Input, PickSelect, useToast } from "./ui";

const CHANGED = "wealthfolio-changed";
const NEW = "new";
const DEPOT_KINDS: AccountKind[] = ["depot", "crypto"];
const MONEY_KINDS: AccountKind[] = ["checking", "savings", "cash", "credit_card"];

let running: Promise<WealthfolioSync> | null = null;

export function runWealthfolioSync(): Promise<WealthfolioSync> {
  if (!running) {
    setSyncStatus("wealthfolio", t("Fetching {bank}...", { bank: "Wealthfolio" }), "Wealthfolio");
    running = api.wealthfolioSync().finally(() => {
      running = null;
      setSyncStatus("wealthfolio", null);
      window.dispatchEvent(new Event(CHANGED));
    });
  }
  return running;
}

export const wealthfolioReady = (info: WealthfolioInfo | null | undefined) => Boolean(info?.url && info.has_key && Object.keys(info.links).length);

export async function syncWealthfolio(toast: ReturnType<typeof useToast>) {
  report(toast, await runWealthfolioSync());
}

function report(toast: ReturnType<typeof useToast>, result: WealthfolioSync) {
  const n = result.accounts.reduce((sum, a) => sum + a.added + a.updated + a.removed, 0);
  if (n || result.accounts.some((a) => a.history > 0)) dataChanged();
  if (n) {
    toast.success(n === 1 ? t("Wealthfolio: 1 change") : t("Wealthfolio: {n} changes", { n }));
  }
  for (const a of result.accounts) {
    const b = a.balance;
    if (b && b.file_cents !== b.midas_cents)
      toast.warn(`${a.account_name}: ${t("Balance in Wealthfolio on {date}: {wealthfolio}, Midas: {midas}", { date: date(b.date), wealthfolio: money(b.file_cents), midas: money(b.midas_cents) })}`);
  }
}

function useWealthfolioInfo() {
  const [info, setInfo] = useState<WealthfolioInfo | null>(null);
  const reload = () =>
    api
      .wealthfolioInfo()
      .then(setInfo)
      .catch(() => setInfo(null));
  useEffect(() => {
    reload();
    window.addEventListener(CHANGED, reload);
    return () => window.removeEventListener(CHANGED, reload);
  }, []);
  useDataChanged(reload);
  return [info, setInfo] as const;
}

export function useWealthfolioAutoSync(ready: boolean) {
  const toast = useToast();
  const started = useRef(false);
  useEffect(() => {
    if (!ready || started.current) return;
    started.current = true;
    afterFirstSync()
      .then(() => api.wealthfolioInfo())
      .then(async (info) => {
        if (!wealthfolioReady(info) || (!isTouch() && isToday(info.synced_at) && !info.history_missing)) return;
        report(toast, await runWealthfolioSync());
      })
      .catch(() => {});
  }, [ready]);
}

const holdsSecurities = (account: WealthfolioAccount) => account.kind === "SECURITIES" || account.kind === "CRYPTO";

function AccountChoice({ info, onInfo }: { info: WealthfolioInfo; onInfo: (info: WealthfolioInfo) => void }) {
  const toast = useToast();
  const midas = useQuery(queries.accounts());
  useDataChanged(midas.reload);
  const [remote, setRemote] = useState<WealthfolioAccount[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    api
      .wealthfolioAccounts()
      .then((list) => {
        setRemote(list);
        setError(null);
      })
      .catch((e) => setError(errorMessage(e)));
  }, [info.url]);

  if (error) return <ErrorNote message={error} />;
  if (!remote || !midas.data) return null;
  const accounts = midas.data.filter((a) => !a.archived && !info.blocked.includes(a.id));

  const choose = async (wf: WealthfolioAccount, value: string) => {
    setBusy(wf.id);
    try {
      let accountId = value || null;
      if (value === NEW) {
        accountId = await api.saveAccount({
          name: wf.name,
          kind: wf.kind === "CRYPTO" ? "crypto" : holdsSecurities(wf) ? "depot" : "savings",
          institution: holdsSecurities(wf) ? wf.group : null,
          iban: null,
          currency: wf.currency,
          opening_balance_cents: 0,
          color: COLORS[accounts.length % COLORS.length],
          in_net_worth: true,
          archived: false,
        });
        dataChanged();
      }
      onInfo(await api.linkWealthfolio(wf.id, wf.name, accountId));
      if (accountId) report(toast, await runWealthfolioSync());
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs font-medium text-muted">{t("Accounts")}</span>
      <span className="text-xs text-muted">{t("Several Wealthfolio accounts can go into the same Midas account.")}</span>
      <ul className="divide-y divide-line">
        {remote.map((wf) => {
          const kinds = holdsSecurities(wf) ? DEPOT_KINDS : MONEY_KINDS;
          const linked = info.links[wf.id] ?? "";
          return (
            <li key={wf.id} className="flex flex-col gap-2 py-2.5 sm:flex-row sm:items-center sm:justify-between sm:gap-4">
              <span className="min-w-0 truncate text-body">{[wf.name, wf.group].filter(Boolean).join(" · ")}</span>
              <PickSelect
                className="sm:w-64"
                aria-label={wf.name}
                value={linked}
                disabled={busy === wf.id}
                onChange={(value) => void choose(wf, value)}
                options={[
                  { value: "", label: t("Don't import") },
                  { value: NEW, label: t("Create new account") },
                  ...accounts.filter((a) => kinds.includes(a.kind)).map((a) => ({ value: a.id, label: a.name, color: a.color })),
                ]}
              />
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export function WealthfolioCard() {
  const toast = useToast();
  const [info, setInfo] = useWealthfolioInfo();
  const [url, setUrl] = useState("");
  const [key, setKey] = useState("");
  const [saving, setSaving] = useState(false);
  const [fetching, setFetching] = useState(false);

  useEffect(() => {
    if (info) setUrl(info.url);
  }, [info?.url]);

  if (!info) return null;
  const connected = Boolean(info.url && info.has_key);
  const linked = Object.keys(info.links).length > 0;
  const dirty = url.trim().replace(/\/+$/, "") !== info.url || key !== "";

  const save = async () => {
    setSaving(true);
    try {
      setInfo(await api.saveWealthfolio(url, key || null));
      setKey("");
      toast.success(t("Saved"));
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const disconnect = async () => {
    try {
      setInfo(await api.saveWealthfolio("", null));
      setUrl("");
      setKey("");
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  const fetchNow = async () => {
    setFetching(true);
    try {
      report(toast, await runWealthfolioSync());
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setFetching(false);
    }
  };

  return (
    <Card title="Wealthfolio" actions={connected && info.synced_at && <Badge>{t("Fetched {time}", { time: relativeTime(info.synced_at) })}</Badge>}>
      <div className="flex flex-col gap-4 p-4">
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          <Field label={t("Address")}>
            <Input
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="https://wealthfolio.example.com"
              inputMode="url"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
            />
          </Field>
          <Field label={t("API key")}>
            <Input
              type="password"
              value={key}
              onChange={(e) => setKey(e.target.value)}
              placeholder={info.has_key ? t("Saved") : t("Needs accounts:read, activities:read and holdings:read")}
              autoComplete="off"
            />
          </Field>
        </div>
        {connected && !dirty && <AccountChoice info={info} onInfo={setInfo} />}
        {info.error && <ErrorNote message={info.error} />}
        <div className="flex w-full flex-col gap-2 sm:w-auto sm:flex-row">
          {dirty && (
            <Button variant="primary" className="w-full sm:w-auto" loading={saving} disabled={!url.trim()} onClick={save}>
              {t("Connect")}
            </Button>
          )}
          {connected && (
            <Button className="w-full sm:w-auto" icon={<RefreshCw className="size-3.5" />} loading={fetching} disabled={dirty || !linked} onClick={fetchNow}>
              {t("Fetch")}
            </Button>
          )}
          {connected && <DeleteButton label={t("Disconnect")} onConfirm={disconnect} variant="secondary" icon={null} armedClassName="" />}
        </div>
      </div>
    </Card>
  );
}

export function WealthfolioSource({ accountId, otherwise }: { accountId: string; otherwise?: ReactNode }) {
  const [info] = useWealthfolioInfo();
  if (!info) return null;
  const remotes = Object.keys(info.links).filter((remote) => info.links[remote] === accountId);
  if (!info.url || !remotes.length) return <>{otherwise}</>;
  const names = remotes.map((remote) => info.names[remote]).filter(Boolean).sort();
  return (
    <section className="flex flex-col gap-1" aria-label={t("Automatic import")}>
      <span className="text-xs font-medium text-muted">{t("Automatic import")}</span>
      <div className="flex items-center gap-3 rounded-md border border-line px-3 py-2.5">
        <RefreshCw className="size-4 shrink-0 text-muted" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-body">{["Wealthfolio", names.join(", ")].filter(Boolean).join(" · ")}</div>
          <div className="text-xs text-muted">{info.synced_at ? t("Fetched {time}", { time: relativeTime(info.synced_at) }) : t("Not fetched yet")}</div>
        </div>
      </div>
      {info.error && (
        <div className="mt-1">
          <ErrorNote message={info.error} />
        </div>
      )}
    </section>
  );
}
