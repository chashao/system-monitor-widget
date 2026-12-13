// Widget shell (milestone 2): live numbers, no charts yet.
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { RateUnit } from "./format";
import { ROW_KEYS, rowView } from "./rows";
import { SNAPSHOT_EVENT, type Snapshot } from "./types";

let unit: RateUnit = "bits";
let last: Snapshot | null = null;

function render(s: Snapshot): void {
  for (const key of ROW_KEYS) {
    const row = document.querySelector<HTMLElement>(`[data-metric="${key}"]`);
    if (!row) continue;
    const view = rowView(s, key, unit);
    row.dataset.state = view.state;
    row.querySelector<HTMLElement>('[data-field="headline"]')!.textContent = view.headline;
    row.querySelector<HTMLElement>('[data-field="detail"]')!.textContent = view.detail;
  }
}

const card = document.getElementById("card")!;

// Drag anywhere on the card (left button). The window position is saved by
// tauri-plugin-window-state.
card.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  void getCurrentWindow().startDragging();
});

// Click the network row to switch between bits and bytes.
document.querySelector('[data-metric="net"]')?.addEventListener("dblclick", () => {
  unit = unit === "bits" ? "bytes" : "bits";
  if (last) render(last);
});

// No browser context menu on a desktop widget (a native one arrives in milestone 3).
window.addEventListener("contextmenu", (e) => e.preventDefault());

void listen<Snapshot>(SNAPSHOT_EVENT, (event) => {
  last = event.payload;
  render(event.payload);
});
