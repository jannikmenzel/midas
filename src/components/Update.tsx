import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Download, X } from "lucide-react";
import { api, errorMessage, type Release } from "../lib/api";
import { UPDATE_EVENT } from "../lib/nav";
import { t } from "../lib/i18n";
import { useMoment } from "./ActionMoment";
import { Badge, Button, cx, IconButton, useToast } from "./ui";

const HEADINGS: Record<string, string> = {
  Added: t("New"),
  Changed: t("Changed"),
  Fixed: t("Fixed"),
  Removed: t("Removed"),
};

const DISMISSED_KEY = "update-dismissed";
const VERSION_KEY = "last-version";

function readDismissed() {
  try {
    return sessionStorage.getItem(DISMISSED_KEY);
  } catch {
    return null;
  }
}

function swapLastVersion(current: string) {
  try {
    const last = localStorage.getItem(VERSION_KEY);
    localStorage.setItem(VERSION_KEY, current);
    return last;
  } catch {
    return current;
  }
}

export function useUpdate() {
  const toast = useToast();
  const moment = useMoment();
  const [available, setAvailable] = useState<Release | null>(null);
  const [current, setCurrent] = useState<string | null>(null);
  const [download, setDownload] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [dismissed, setDismissed] = useState(readDismissed);

  useEffect(() => {
    api
      .updateStatus()
      .then((s) => {
        setAvailable(s.available);
        setCurrent(s.current);
        setDownload(s.download);
      })
      .catch(() => {});
    const onChecked = (e: Event) => setAvailable((e as CustomEvent<Release | null>).detail);
    window.addEventListener(UPDATE_EVENT, onChecked);
    const unlisten = listen<Release>("update-available", (e) => setAvailable(e.payload));
    return () => {
      window.removeEventListener(UPDATE_EVENT, onChecked);
      unlisten.then((off) => off()).catch(() => {});
    };
  }, []);

  const install = async () => {
    if (!available) return;
    setInstalling(true);
    try {
      if (download) {
        await api.installUpdate();
        toast.success(t("Download started. Open the file to install the update."));
        setInstalling(false);
        return;
      }
      await moment.run(
        { title: t("Installing update"), detail: t("Version {current}, Midas restarts afterwards", { current: available.version }) },
        () => api.installUpdate().then(() => new Promise<void>(() => {})),
        () => ({ title: `Midas ${available.version}`, detail: t("Update installed") }),
      );
    } catch (e) {
      toast.error(errorMessage(e));
      setInstalling(false);
    }
  };

  const dismiss = () => {
    if (!available) return;
    try {
      sessionStorage.setItem(DISMISSED_KEY, available.version);
    } catch {
    }
    setDismissed(available.version);
  };

  return { available, current, download, installing, install, hinted: !!available && dismissed !== available.version, dismiss };
}

export type UpdateState = ReturnType<typeof useUpdate>;

export function useInstalledNotice(current: string | null) {
  const toast = useToast();
  useEffect(() => {
    if (!current) return;
    const last = swapLastVersion(current);
    if (last && last !== current && current.localeCompare(last, undefined, { numeric: true }) > 0) {
      toast.success(t("Midas {version} installed", { version: current }));
    }
  }, [current]);
}

export function UpdateHint({ update, onOpen, className }: { update: UpdateState; onOpen: () => void; className?: string }) {
  if (!update.hinted || !update.available) return null;
  return (
    <div className={cx("raised flex items-center gap-1 rounded-md border border-line bg-panel py-1.5 pr-1 pl-2.5", className)}>
      <button type="button" onClick={onOpen} className="flex min-w-0 flex-1 items-center gap-2 text-left">
        <Download className="size-3.5 shrink-0 text-info" />
        <span className="min-w-0">
          <span className="block truncate text-xs">{t("Update available")}</span>
          <span className="block text-2xs text-muted">{t("Version {current}", { current: update.available.version })}</span>
        </span>
      </button>
      <IconButton label={t("Close")} onClick={update.dismiss}>
        <X className="size-3.5" />
      </IconButton>
    </div>
  );
}

export function inline(text: string) {
  return text.split(/(\*\*.+?\*\*|`[^`]+`)/g).map((part, i) => {
    if (i % 2 === 0) return part;
    if (part.startsWith("`")) return <code key={i} className="rounded bg-subtle px-1 font-mono text-2xs">{part.slice(1, -1)}</code>;
    return <strong key={i} className="font-semibold">{part.slice(2, -2)}</strong>;
  });
}

export function UpdateNotes({ update }: { update: UpdateState }) {
  const release = update.available;
  if (!release) return null;
  return (
    <div className="flex flex-col gap-3 rounded-md border border-line bg-subtle p-3">
      <span className="flex items-center gap-2 text-body font-medium">
        {t("Update available")}
        <Badge tone="info">{release.version}</Badge>
      </span>
      {release.notes.map((section, i) => (
        <section key={i} className="flex flex-col gap-1.5">
          {section.title && <h3 className="text-2xs font-semibold tracking-wide text-muted uppercase">{HEADINGS[section.title] ?? section.title}</h3>}
          <ul className="flex flex-col gap-1">
            {section.items.map((item, j) => (
              <li key={j} className="flex gap-2 text-body">
                <span className="mt-2 size-1 shrink-0 rounded-full bg-muted" />
                <span>{inline(item)}</span>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <div>
        <Button size="sm" variant="primary" icon={<Download className="size-3.5" />} loading={update.installing} onClick={update.install}>
          {update.download ? t("Download update") : t("Update now")}
        </Button>
      </div>
    </div>
  );
}
