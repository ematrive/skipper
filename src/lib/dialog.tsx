import { useEffect, useState } from "react";
import { SecretInput } from "./SecretInput";

export interface FormField {
  name: string;
  label: string;
  value?: string;
  placeholder?: string;
  multiline?: boolean;
  /** Password: not shown while typed. */
  secret?: boolean;
  options?: { value: string; label: string }[];
  /** A checkbox: its value is "1" or "" (`value: "1"` = ticked). */
  checkbox?: boolean;
}

interface Pending {
  title: string;
  body: string;
  confirmLabel: string;
  danger: boolean;
  fields?: FormField[];
  resolve: (values: Record<string, string> | null) => void;
}

let push: ((p: Pending) => void) | null = null;

/** First field: focused with the caret after the current value (not at the start). */
const caretAtEnd = (el: HTMLInputElement | null) => {
  if (!el) return;
  requestAnimationFrame(() => {
    el.focus();
    const n = el.value.length;
    try {
      el.setSelectionRange(n, n);
    } catch {
      /* type without selection */
    }
  });
};

/** Promise-based confirmation modal (native confirm() is unreliable in webviews). */
export function confirmDialog(opts: { title: string; body: string; confirmLabel?: string; danger?: boolean }) {
  return new Promise<boolean>((resolve) => {
    if (!push) return resolve(false);
    push({ confirmLabel: "Conferma", danger: false, ...opts, resolve: (v) => resolve(v !== null) });
  });
}

/** Modal with input fields; resolves to the values, or null when cancelled. */
export function formDialog(opts: { title: string; body?: string; fields: FormField[]; confirmLabel?: string; danger?: boolean }) {
  return new Promise<Record<string, string> | null>((resolve) => {
    if (!push) return resolve(null);
    push({ body: "", confirmLabel: "OK", danger: false, ...opts, resolve });
  });
}

export function DialogHost() {
  const [p, setP] = useState<Pending | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  useEffect(() => {
    push = (next) => {
      setValues(Object.fromEntries((next.fields ?? []).map((f) => [f.name, f.value ?? f.options?.[0]?.value ?? ""])));
      setP(next);
    };
    return () => {
      push = null;
    };
  }, []);
  if (!p) return null;
  const close = (ok: boolean) => {
    p.resolve(ok ? values : null);
    setP(null);
  };
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/40" data-dialog onClick={() => close(false)}>
      <form
        className="anim-pop max-h-[90vh] w-[520px] overflow-auto rounded-lg border border-zinc-200 bg-white p-5 shadow-xl dark:border-zinc-800 dark:bg-zinc-900"
        onClick={(e) => e.stopPropagation()}
        onSubmit={(e) => {
          e.preventDefault();
          close(true);
        }}
        onKeyDown={(e) => e.key === "Escape" && close(false)}
      >
        <h2 className="mb-2 text-base font-semibold">{p.title}</h2>
        {p.body && <p className="mb-4 whitespace-pre-wrap text-zinc-600 select-text dark:text-zinc-300">{p.body}</p>}
        {p.fields?.map((f, i) =>
          f.checkbox ? (
            <label key={f.name} className="mb-3 flex items-center gap-2">
              <input type="checkbox" className="size-4" checked={values[f.name] === "1"} onChange={(e) => setValues({ ...values, [f.name]: e.target.checked ? "1" : "" })} />
              <span>{f.label}</span>
            </label>
          ) : (
          <label key={f.name} className="mb-3 block">
            <span className="label">{f.label}</span>
            {f.options ? (
              <select className="field" value={values[f.name]} onChange={(e) => setValues({ ...values, [f.name]: e.target.value })}>
                {f.options.map((o) => (
                  <option key={o.value} value={o.value}>
                    {o.label}
                  </option>
                ))}
              </select>
            ) : f.multiline ? (
              <textarea
                className="field h-32 font-mono text-xs"
                autoFocus={i === 0}
                placeholder={f.placeholder}
                value={values[f.name]}
                onChange={(e) => setValues({ ...values, [f.name]: e.target.value })}
              />
            ) : (
              f.secret ? (
                <SecretInput className="field font-mono" autoFocus={i === 0} ref={i === 0 ? caretAtEnd : undefined} placeholder={f.placeholder} value={values[f.name]} onChange={(e) => setValues({ ...values, [f.name]: e.target.value })} />
              ) : (
              <input
                className="field font-mono"
                type="text"
                autoFocus={i === 0}
                ref={i === 0 ? caretAtEnd : undefined}
                placeholder={f.placeholder}
                value={values[f.name]}
                onChange={(e) => setValues({ ...values, [f.name]: e.target.value })}
              />
              )
            )}
          </label>
          ),
        )}
        <div className="mt-2 flex justify-end gap-2">
          <button type="button" className="btn" onClick={() => close(false)}>
            Annulla
          </button>
          <button type="submit" className={p.danger ? "btn btn-danger" : "btn btn-primary"} autoFocus={!p.fields?.length}>
            {p.confirmLabel}
          </button>
        </div>
      </form>
    </div>
  );
}
