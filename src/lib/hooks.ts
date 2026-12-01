import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage } from "./api";
import type { Query } from "./queries";

const cache = new Map<string, unknown>();

export function useAsync<T>(fn: () => Promise<T>, deps: unknown[], key?: string) {
  const [data, setData] = useState<T | null>(() => (key && cache.has(key) ? (cache.get(key) as T) : null));
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const seq = useRef(0);

  const reload = useCallback(() => {
    const id = ++seq.current;
    setLoading(true);
    return fn()
      .then((d) => {
        if (key) cache.set(key, d);
        if (id === seq.current) {
          setData(d);
          setError(null);
        }
        return d;
      })
      .catch((e) => {
        if (id === seq.current) setError(errorMessage(e));
        return undefined;
      })
      .finally(() => {
        if (id === seq.current) setLoading(false);
      });
  }, deps);

  useEffect(() => {
    reload();
  }, [reload]);

  return { data, error, loading, reload, setData };
}

export function useQuery<T>(query: Query<T>) {
  return useAsync(query.fn, [query.key], query.key);
}

export function prefetch(list: Query<unknown>[]): Promise<void> {
  return Promise.all(list.map((q) => q.fn().then((data) => void cache.set(q.key, data)).catch(() => undefined))).then(() => undefined);
}

export function useDebounced<T>(value: T, ms = 250): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return v;
}
