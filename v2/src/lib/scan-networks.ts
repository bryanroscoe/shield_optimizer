import type { ScanNetwork } from "./types";

export interface ScanNetworkOption {
  /// The adapter's first subnet; choosing it sweeps every /24 of the adapter.
  value: string;
  label: string;
  /// "All networks" sweeps it.
  automatic: boolean;
}

/// One option per adapter. An adapter wider than /24 holds two subnets (the
/// gateway's and its own) and is still listed once.
export function scanNetworkOptions(networks: ScanNetwork[]): ScanNetworkOption[] {
  const byInterface = new Map<string, ScanNetwork[]>();
  for (const network of networks) {
    byInterface.set(network.interface, [...(byInterface.get(network.interface) ?? []), network]);
  }
  return [...byInterface.entries()].map(([name, list]) => ({
    value: list[0].subnet,
    label: `${name} · ${list.map((n) => `${n.subnet}.0/24`).join(", ")}`,
    automatic: list.some((n) => n.automatic),
  }));
}

/// The option a saved subnet selects, or null when no adapter holds it.
export function optionForSaved(networks: ScanNetwork[], saved: string | null): string | null {
  const adapter = networks.find((n) => n.subnet === saved)?.interface;
  if (adapter === undefined) return null;
  return networks.find((n) => n.interface === adapter)?.subnet ?? null;
}
