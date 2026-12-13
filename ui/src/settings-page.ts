// Settings window: edit, validate, save through the Rust side (which stores
// the settings and applies them to the widget and sampler).
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { DEFAULT_SETTINGS, type Settings, validate } from "./settings";

const form = document.getElementById("settings") as HTMLFormElement;

function field<T extends HTMLInputElement | HTMLSelectElement>(name: string): T {
  return form.elements.namedItem(name) as T;
}

function fill(s: Settings): void {
  field<HTMLInputElement>("latencyTarget").value = s.latencyTarget;
  field<HTMLInputElement>("latency.amberMs").value = String(s.latency.amberMs);
  field<HTMLInputElement>("latency.redMs").value = String(s.latency.redMs);
  field<HTMLInputElement>("latency.lossRedPct").value = String(s.latency.lossRedPct);
  field<HTMLInputElement>("ram.amberPct").value = String(s.ram.amberPct);
  field<HTMLInputElement>("ram.redPct").value = String(s.ram.redPct);
  field<HTMLInputElement>("ram.commitRedPct").value = String(s.ram.commitRedPct);
  field<HTMLSelectElement>("rateUnit").value = s.rateUnit;
  field<HTMLSelectElement>("windowMode").value = s.windowMode;
  field<HTMLInputElement>("opacity").value = String(Math.round(s.opacity * 100));
  field<HTMLInputElement>("startOnLogin").checked = s.startOnLogin;
  showOpacity();
}

function num(name: string): number {
  return Number(field<HTMLInputElement>(name).value);
}

function read(): Settings {
  return {
    latencyTarget: field<HTMLInputElement>("latencyTarget").value.trim(),
    latency: { amberMs: num("latency.amberMs"), redMs: num("latency.redMs"), lossRedPct: num("latency.lossRedPct") },
    ram: { amberPct: num("ram.amberPct"), redPct: num("ram.redPct"), commitRedPct: num("ram.commitRedPct") },
    rateUnit: field<HTMLSelectElement>("rateUnit").value as Settings["rateUnit"],
    windowMode: field<HTMLSelectElement>("windowMode").value as Settings["windowMode"],
    opacity: num("opacity") / 100,
    startOnLogin: field<HTMLInputElement>("startOnLogin").checked,
  };
}

function showErrors(errors: Record<string, string>): void {
  for (const el of document.querySelectorAll<HTMLElement>("[data-error]")) {
    el.textContent = errors[el.dataset.error!] ?? "";
  }
}

function showOpacity(): void {
  (form.elements.namedItem("opacityOut") as HTMLOutputElement).value = `${field<HTMLInputElement>("opacity").value}%`;
}

field<HTMLInputElement>("opacity").addEventListener("input", showOpacity);

form.addEventListener("submit", async (e) => {
  e.preventDefault();
  const next = read();
  const errors = validate(next);
  showErrors(errors);
  if (Object.keys(errors).length > 0) return;
  try {
    await invoke("save_settings", { settings: next });
    await getCurrentWindow().close();
  } catch (err) {
    showErrors({ save: `Couldn't save: ${String(err)}` });
  }
});

document.getElementById("cancel")!.addEventListener("click", () => void getCurrentWindow().close());
document.getElementById("reset")!.addEventListener("click", () => {
  fill(DEFAULT_SETTINGS);
  showErrors({});
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") void getCurrentWindow().close();
});

void invoke<Settings>("get_settings")
  .then(fill)
  .catch((err) => {
    fill(DEFAULT_SETTINGS);
    showErrors({ save: `Couldn't load settings: ${String(err)}` });
  });
