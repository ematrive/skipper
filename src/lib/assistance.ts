/**
 * The «Assistenza» page (investigations and helpdesk requests): opened from anywhere with some
 * filters already set (the Home's «in attesa», a server's Panoramica).
 */
import { openTool } from "./nav";

export type AssistanceKind = "all" | "inv" | "req";
/** Investigations: aperta / chiusa; requests: attesa, presa, risolta, scartata. */
export type AssistanceStatus = "" | "aperta" | "chiusa" | "attesa" | "presa" | "risolta" | "scartata";
/** Days back, or 0 = all. */
export type AssistancePeriod = 7 | 30 | 90 | 365 | 0;

export interface AssistanceFilters {
  kind: AssistanceKind;
  status: AssistanceStatus;
  server: string;
  customer: string;
  period: AssistancePeriod;
  q: string;
  mine: boolean;
}

export const DEFAULT_FILTERS: AssistanceFilters = { kind: "all", status: "", server: "", customer: "", period: 30, q: "", mine: false };

export const FILTERS_EVENT = "connector:assistance-filters";
let pending: Partial<AssistanceFilters> | null = null;

/** Filters asked for by whoever opened the page (taken once). */
export function takeAssistanceFilters() {
  const p = pending;
  pending = null;
  return p;
}

/** Opens the page with these filters (the others back to the default). */
export function openAssistance(f: Partial<AssistanceFilters> = {}) {
  pending = f;
  window.dispatchEvent(new CustomEvent(FILTERS_EVENT, { detail: f }));
  openTool("assistance");
}
