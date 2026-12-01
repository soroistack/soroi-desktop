import { useSyncExternalStore } from "react";

export const AUR_HELPERS = ["yay", "paru"] as const;
export type AurHelper = (typeof AUR_HELPERS)[number];

const KEY = "aur-helper";
const listeners = new Set<() => void>();
let chosen: AurHelper | undefined;

function current(): AurHelper {
  if (!chosen) {
    // Storage throws in some private windows.
    try {
      chosen = localStorage.getItem(KEY) === "paru" ? "paru" : "yay";
    } catch {
      chosen = "yay";
    }
  }
  return chosen;
}

export function setAurHelper(helper: AurHelper) {
  chosen = helper;
  try {
    localStorage.setItem(KEY, helper);
  } catch {
    // The choice then lasts until the page closes.
  }
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** The AUR helper this viewer uses. Every Arch command on the page follows it. */
export const useAurHelper = () => useSyncExternalStore(subscribe, current, (): AurHelper => "yay");
