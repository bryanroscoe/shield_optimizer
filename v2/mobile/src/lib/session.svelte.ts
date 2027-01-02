// Shared session store — a runes singleton holding the live connection, the
// entitlement, connection liveness, and a small cache of the health report so
// the Dashboard and Diagnostics screens don't each re-fetch it. Screens import
// `session` instead of receiving prop-drilled `any`.
//
// The one canonical `deviceLabel` lives here (via deviceLabelOf).

import { api } from "./api";
import { onConnectionLost, setConnectionGeneration } from "./connectionEvents";
import { findDiscoveredEndpointForSaved } from "./discoveryRows";
import { normalizeHardwareId, savedDeviceMatchesConnection } from "./identity";
import {
  cachedDeviceName,
  listSavedDevices,
  normalizeMac,
  recordSavedMac,
  rememberDevice,
  setAutoConnect,
} from "./savedDevices";
import { deviceLabelOf } from "./types";
import { parseSupport, type SupportInfo } from "../../../shared/support";
import type {
  ConnectResult,
  Device,
  DiscoveryResult,
  Entitlement,
  HealthReport,
  SavedDevice,
} from "./types";

export type Liveness = "idle" | "connecting" | "live" | "reconnecting" | "lost";

type SavedDialOptions = { allowWake?: boolean; recovery?: boolean };
const REQUEST_ACCESS = "ADB needs authorization. Tap Retry to request access on the TV.";

function identityFailure(expectedId: string, device: Device): string {
  const actualId = normalizeHardwareId(device.properties?.serial_number);
  if (actualId === expectedId) return "";
  return actualId
    ? "A different TV answered at this address. Scan for TVs or enter its address to connect as a new TV."
    : "Couldn't verify the saved TV's identity. Scan for TVs or enter its address to connect as a new TV.";
}

class Session {
  private connectionGeneration = $state(Date.now() * 1000);
  private healthGeneration = 0;
  private refreshingAfterRecovery = false;
  private healthLoadingSerial = "";
  private bloatGeneration = 0;
  private bloatConnectionGeneration = 0;
  private recovering: { generation: number; promise: Promise<boolean> } | null = null;
  private recoveryAttempted = false;
  private reconnectIdentityChanged = false;
  private macReadIds = new Set<string>();

  get generation(): number {
    return this.connectionGeneration;
  }

  private nextGeneration(): number {
    this.connectionGeneration = Math.max(this.connectionGeneration + 1, Date.now() * 1000);
    setConnectionGeneration(this.connectionGeneration);
    return this.connectionGeneration;
  }

  connectedDevice = $state<Device | null>(null);
  /// Which TV the session is on. `generation` moves on every connect, silent
  /// redial and disconnect; this moves only when the TV may have changed: a
  /// different serial, a hardware id that differs or that either side can't
  /// report (sameness is never inferred from the address alone), or no TV at
  /// all. A silent reconnect to the same verified TV keeps it, so a screen can
  /// keep what the person was doing (text typed into Send Text) across a
  /// liveness blip, while still refusing to send over a dead link.
  deviceEpoch = $state(0);
  host = $state("");
  connectPort = $state(5555);
  entitlement = $state<Entitlement>("free");
  /// Remaining Free-tier trial disables reported by the backend. Defaults to 0
  /// (fail closed) until `free_disable_status` answers.
  freeDisablesRemaining = $state(0);
  freeDisablesLimit = $state(0);
  freeDisableLoaded = false;
  liveness = $state<Liveness>("idle");
  /// True while Optimize is applying a plan; tabs lock so the loop can't be
  /// orphaned by navigating away.
  applyInProgress = $state(false);
  /// Set when the last `rememberCurrentDevice()` found a different device at
  /// this row's address than the one saved (see savedDevices.ts). Screens
  /// read and clear it once to show an honest "different device" note rather
  /// than silently keeping the old TV's name.
  identityNote = $state("");
  reconnectFailure = $state("");
  /// Name of the saved TV being dialed while a different TV's profile is still held.
  switchingTo = $state("");
  private savedDial = 0;

  private setReconnectFailure(message: string, changed = false): void {
    this.reconnectFailure = message;
    this.reconnectIdentityChanged = changed;
  }

  private recordReconnectFailure(result: ConnectResult): void {
    if (result.identity_mismatch) {
      this.setReconnectFailure(result.message, result.identity_mismatch === "changed");
    } else if (result.approval === "required" && !this.reconnectIdentityChanged) {
      this.setReconnectFailure(REQUEST_ACCESS);
    } else if (this.reconnectFailure === REQUEST_ACCESS) {
      this.setReconnectFailure("");
    }
  }

  // Shared health cache. `healthLoaded` tracks a load *attempt* (an errored
  // load still counts as loaded so we render the error, not a spinner forever).
  // Mutating actions call `invalidateHealth()` which keeps stale data on screen
  // but lets the next screen visit refetch — no empty flash.
  health = $state<HealthReport | null>(null);
  healthLoaded = $state(false);
  healthLoading = $state(false);
  healthError = $state("");

  // Enabled and installed counts for the recommended catalog, cached like
  // health. Missing packages contribute to neither count.
  bloatCount = $state(0);
  /// Installed recommended packages (enabled + disabled), not catalog size.
  bloatTotal = $state(0);
  bloatLoaded = $state(false);
  bloatLoading = $state(false);
  bloatError = $state("");

  get serial(): string {
    return this.connectedDevice?.serial ?? "";
  }

  get isPro(): boolean {
    return this.entitlement === "pro";
  }

  get hasFreeDisable(): boolean {
    return !this.isPro && this.freeDisablesRemaining > 0;
  }

  get deviceLabel(): string {
    const reported = this.connectedDevice?.properties?.friendly_name?.trim();
    if (reported) return reported;
    const cached = cachedDeviceName(
      this.host,
      this.connectPort,
      this.connectedDevice?.properties?.serial_number ?? undefined,
    );
    if (cached) return cached;
    return deviceLabelOf(this.connectedDevice);
  }

  /// The connected TV's support tier. `unknown` (claims nothing) whenever no
  /// profile was read; never derived from a saved row or an address.
  get support(): SupportInfo {
    return parseSupport(this.connectedDevice?.support);
  }

  get isConnected(): boolean {
    return this.connectedDevice != null && this.liveness === "live";
  }

  /// Wire the api-level "connection lost" signal. Called once from App.
  attachConnectionWatch(): () => void {
    return onConnectionLost((generation) => {
      if (generation === this.connectionGeneration) void this.recoverOrMarkLost();
    });
  }

  // ---- Discovery / connect flow (called by Onboarding) ----

  async scan(): Promise<DiscoveryResult> {
    return api.wirelessDiscover();
  }

  async pair(host: string, port: number, code: string): Promise<ConnectResult> {
    return api.wirelessPair(host, port, code);
  }

  /// Connect an on-TV companion session to this TV's local `adbd` (`127.0.0.1:5555`
  /// or an Android 11+ Wireless Debugging port). Backend refuses Fire OS loopback.
  async connectSelf(
    port = 5555,
    onAttempt?: (generation: number) => void,
  ): Promise<ConnectResult> {
    if (this.applyInProgress) {
      return { ok: false, message: "Stop the current operation before switching TVs." };
    }
    const generation = this.nextGeneration();
    this.liveness = "connecting";
    this.identityNote = "";
    onAttempt?.(generation);
    const previousSerial = this.serial;
    const previousId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
    let replaced = false;
    try {
      const result = await api.wirelessConnectSelf(generation, port);
      if (generation !== this.connectionGeneration) {
        return { ok: false, message: "Connection attempt canceled." };
      }
      if (!result.ok) {
        await this.restoreCurrentLiveness(generation);
        return result;
      }
      replaced = true;
      const connected = result.host || "127.0.0.1";
      const found = await this.deviceAtEndpoint(connected, port);
      if (generation !== this.connectionGeneration) {
        return { ok: false, message: "Connection attempt canceled." };
      }
      this.connectedDevice = null;
      this.clearDeviceData();
      this.host = connected;
      this.connectPort = port;
      this.connectedDevice = found;
      this.liveness = this.connectedDevice ? "live" : "lost";
      let mismatch = false;
      if (this.connectedDevice) {
        this.setReconnectFailure("");
        this.recoveryAttempted = false;
        mismatch = this.rememberCurrentDevice();
        setAutoConnect(true);
      }
      this.settleDevice(previousSerial, previousId, mismatch);
      return this.connectedDevice
        ? result
        : { ok: false, message: "Local adbd disconnected before the TV profile could be loaded." };
    } catch (error) {
      if (generation === this.connectionGeneration) {
        if (replaced) {
          this.connectedDevice = null;
          this.clearDeviceData();
          this.host = "127.0.0.1";
          this.connectPort = port;
          this.liveness = "lost";
          this.deviceEpoch += 1;
        } else {
          await this.restoreCurrentLiveness(generation);
        }
      }
      throw error;
    }
  }

  /// Connect and, on success, resolve the real device via list_devices and go
  /// live. Returns the raw ConnectResult so the caller can surface errors.
  /// `onAttempt` receives this attempt's generation, the only value
  /// `cancelConnect` accepts, so a screen can never cancel a connection it
  /// did not start.
  async connect(
    rawHost: string,
    port: number,
    onAttempt?: (generation: number) => void,
    expectedId?: string,
    recovery = false,
  ): Promise<ConnectResult> {
    if (this.applyInProgress) return { ok: false, message: "Stop the current operation before switching TVs." };
    // The backend trims too; the stored host has to match the serial it lists.
    const host = rawHost.trim();
    const generation = this.nextGeneration();
    this.liveness = "connecting";
    this.identityNote = "";
    onAttempt?.(generation);
    const previousSerial = this.serial;
    const previousId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
    let replaced = false;
    try {
      const result = await api.wirelessConnect(host, port, generation, expectedId, recovery);
      if (generation !== this.connectionGeneration) return { ok: false, message: "Connection attempt canceled." };
      if (!result.ok) {
        await this.restoreCurrentLiveness(generation);
        if (generation === this.connectionGeneration && this.connectedDevice && !this.isConnected &&
          this.host === host && this.connectPort === port) {
          this.recordReconnectFailure(result);
        }
        return result;
      }
      replaced = true;
      // The backend tidies harmless typos (`192.168.1.8.`) and lists the TV
      // under the host it actually connected to.
      const connected = result.host || host;
      const found = await this.deviceAtEndpoint(connected, port);
      if (generation !== this.connectionGeneration) return { ok: false, message: "Connection attempt canceled." };
      const refusal = found && expectedId ? identityFailure(expectedId, found) : "";
      if (refusal) {
        if (await this.rejectConnection(generation)) {
          if (this.connectedDevice && this.host === connected && this.connectPort === port) {
            this.setReconnectFailure(refusal, !!normalizeHardwareId(found?.properties?.serial_number));
          }
          return { ok: false, message: refusal };
        }
        return { ok: false, message: "Connection attempt canceled." };
      }
      // The backend has replaced its connection, so whatever device object we
      // held describes a socket that no longer exists. Drop it before the new
      // host is published so no render can pair the old name with the new IP.
      this.connectedDevice = null;
      this.clearDeviceData();
      this.host = connected;
      this.connectPort = port;
      this.connectedDevice = found;
      this.liveness = this.connectedDevice ? "live" : "lost";
      let mismatch = false;
      if (this.connectedDevice) {
        this.setReconnectFailure("");
        this.recoveryAttempted = false;
        // Remember this TV so the next launch can offer it, and allow a
        // silent redial of it because the user chose it explicitly.
        mismatch = this.rememberCurrentDevice();
        setAutoConnect(true);
        const verifiedId = normalizeHardwareId(this.connectedDevice.properties?.serial_number);
        if (verifiedId) void this.readMacOnce(verifiedId, this.connectedDevice.serial, connected);
      }
      this.settleDevice(previousSerial, previousId, mismatch);
      return this.connectedDevice ? result : { ok: false, message: "The TV disconnected before its profile could be loaded." };
    } catch (error) {
      if (generation === this.connectionGeneration) {
        if (replaced) {
          this.connectedDevice = null;
          this.clearDeviceData();
          this.host = host;
          this.connectPort = port;
          this.liveness = "lost";
          this.deviceEpoch += 1;
        } else {
          await this.restoreCurrentLiveness(generation);
        }
      }
      throw error;
    }
  }

  private async readMacOnce(hardwareId: string, serial: string, host: string): Promise<void> {
    const id = normalizeHardwareId(hardwareId);
    if (!id || this.macReadIds.has(id)) return;
    this.macReadIds.add(id);
    try {
      const read = await api.deviceMacAddress(serial, host || null);
      recordSavedMac(id, read);
    } catch {
      // Best effort: an unreadable MAC simply leaves Wake-on-LAN unavailable.
    }
  }

  private async rediscoverSavedEndpoint(
    hardwareId: string | undefined,
    host: string,
    port: number,
    activeGen: number,
  ): Promise<{ host: string; port: number } | null> {
    const id = normalizeHardwareId(hardwareId);
    if (!id || this.connectionGeneration !== activeGen) return null;
    try {
      const discovery = await api.wirelessDiscover();
      if (this.connectionGeneration !== activeGen) return null;
      return findDiscoveredEndpointForSaved(discovery.devices, id, host, port);
    } catch {
      return null;
    }
  }

  async connectSaved(
    device: SavedDevice,
    onAttempt?: (generation: number) => void,
    opts?: SavedDialOptions,
  ): Promise<ConnectResult> {
    const dial = ++this.savedDial;
    const currentId = this.connectedDevice?.properties?.serial_number ?? undefined;
    const isSwitch =
      this.connectedDevice !== null &&
      !savedDeviceMatchesConnection(device, this.host, this.connectPort, currentId);
    this.switchingTo = isSwitch ? device.name : "";
    try {
      return await this.dialSaved(device, onAttempt, opts);
    } finally {
      if (dial === this.savedDial) this.switchingTo = "";
    }
  }

  private async dialSaved(
    device: SavedDevice,
    onAttempt?: (generation: number) => void,
    opts?: SavedDialOptions,
  ): Promise<ConnectResult> {
    const expectedId = normalizeHardwareId(device.hardwareId);
    let activeGen = 0;
    const track = (generation: number) => {
      activeGen = generation;
      onAttempt?.(generation);
    };
    const dial = (host: string, port: number) => this.connect(host, port, track, expectedId, opts?.recovery);
    // Discovery and Wake can retry a missing endpoint. Once the TV has
    // received an approval request, another attempt needs another tap.
    const done = (result: ConnectResult) =>
      result.ok || result.identity_mismatch || result.approval === "requested" || this.connectionGeneration !== activeGen;
    const first = await dial(device.host, device.connectPort);
    if (done(first)) {
      return first;
    }

    let lastResult = first;
    const mac = normalizeMac(device.mac);
    const shouldTryMdns = Boolean(expectedId);
    const shouldTryWake = Boolean(opts?.allowWake && mac);
    if (!shouldTryMdns && !shouldTryWake) {
      return lastResult;
    }

    const fallbackLiveness = this.liveness;
    this.liveness = "connecting";
    let dialedAgain = false;
    try {
      if (expectedId) {
        const found = await this.rediscoverSavedEndpoint(expectedId, device.host, device.connectPort, activeGen);
        if (this.connectionGeneration !== activeGen) {
          return { ok: false, message: "Connection attempt canceled." };
        }
        if (found) {
          dialedAgain = true;
          lastResult = await dial(found.host, found.port);
          if (done(lastResult)) {
            return lastResult;
          }
        }
      }

      if (opts?.allowWake && mac) {
        try {
          const woke = await api.wakeDevice(mac, device.host);
          if (this.connectionGeneration !== activeGen) {
            return { ok: false, message: "Connection attempt canceled." };
          }
          if (woke.sent > 0) {
            await new Promise((resolve) => setTimeout(resolve, 2000));
            if (this.connectionGeneration !== activeGen) {
              return { ok: false, message: "Connection attempt canceled." };
            }
            dialedAgain = true;
            lastResult = await dial(device.host, device.connectPort);
            if (done(lastResult)) {
              return lastResult;
            }
            if (expectedId) {
              const found = await this.rediscoverSavedEndpoint(expectedId, device.host, device.connectPort, activeGen);
              if (this.connectionGeneration !== activeGen) {
                return { ok: false, message: "Connection attempt canceled." };
              }
              if (found) {
                dialedAgain = true;
                lastResult = await dial(found.host, found.port);
              }
            }
          }
        } catch {
          // Best-effort wake: keep the connection result if sending WoL fails.
        }
      }
      return lastResult;
    } finally {
      if (!dialedAgain && this.connectionGeneration === activeGen && this.liveness === "connecting") {
        this.liveness = fallbackLiveness;
      }
    }
  }

  private async deviceAtEndpoint(host: string, port: number): Promise<Device | null> {
    const list = await api.listDevices();
    const expected = `${host}:${port}`;
    return list.find((device) => device.serial === expected && device.status === "device") ?? null;
  }

  private async rejectConnection(expected: number): Promise<boolean> {
    if (expected !== this.connectionGeneration) return false;
    const generation = this.nextGeneration();
    try {
      // Retire only the rejected connection. Never tear down a newer choice.
      await api.wirelessCancelConnect(generation, expected);
    } catch {
      // Keep the interface offline even if backend cleanup failed.
    }
    if (generation !== this.connectionGeneration) return false;
    if (this.connectedDevice) this.deviceEpoch += 1;
    this.liveness = this.connectedDevice ? "lost" : "idle";
    return true;
  }

  /// Re-read the device list. Results are discarded when a newer connection
  /// attempt started in the meantime. Resolves true when the backend still
  /// lists this connection. When it doesn't, the last profile is kept so the
  /// banner can name the TV, Retry and the network-return redial still have a
  /// target, and a live session turns lost.
  async refreshDevices(generation = this.connectionGeneration): Promise<boolean> {
    const found = await this.deviceAtEndpoint(this.host, this.connectPort);
    if (generation !== this.connectionGeneration) return false;
    if (found) {
      const expectedId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
      if (!expectedId || !identityFailure(expectedId, found)) {
        this.connectedDevice = found;
        return true;
      }
    }
    if (this.connectedDevice && this.liveness === "live") this.liveness = "lost";
    return false;
  }

  /// Explicit user disconnect. Also turns off launch auto-dial so a process
  /// kill can't resurrect the connection the user just ended.
  async disconnect(): Promise<boolean> {
    if (this.applyInProgress) return false;
    const generation = this.nextGeneration();
    setAutoConnect(false);
    try {
      await api.wirelessDisconnect(generation);
    } catch {
      // best-effort; we're tearing down regardless
    }
    if (generation !== this.connectionGeneration) return false;
    this.reset();
    return true;
  }

  /// Cancel the connect attempt `expected` names. Anything else -- a newer
  /// attempt, a silent redial, or the live connection itself -- is left alone.
  async cancelConnect(expected: number): Promise<void> {
    if (expected !== this.connectionGeneration || this.liveness !== "connecting") return;
    const generation = this.nextGeneration();
    if (!this.connectedDevice) this.liveness = "idle";
    let failure: unknown = null;
    try {
      await api.wirelessCancelConnect(generation, expected);
    } catch (e) {
      failure = e ?? "Couldn't cancel the connection attempt.";
    }
    if (generation !== this.connectionGeneration) return;
    await this.restoreCurrentLiveness(generation);
    if (failure !== null && generation === this.connectionGeneration) throw failure;
  }

  async reconnect(opts?: SavedDialOptions): Promise<ConnectResult> {
    const expectedId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
    const savedMatch = expectedId
      ? listSavedDevices().find((row) => normalizeHardwareId(row.hardwareId) === expectedId)
      : undefined;
    if (savedMatch) {
      return this.connectSaved(
        {
          ...savedMatch,
          host: this.host || savedMatch.host,
          connectPort: this.connectPort || savedMatch.connectPort,
        },
        undefined,
        opts,
      );
    }
    return this.connect(this.host, this.connectPort, undefined, expectedId, opts?.recovery);
  }

  /// Send a best-effort Wake-on-LAN packet to the active TV if a verified
  /// saved MAC address is stored for it. Never guesses by IP alone.
  async wakeCurrentSavedTv(): Promise<boolean> {
    const expectedId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
    if (!expectedId) return false;
    const savedMatch = listSavedDevices().find((row) => normalizeHardwareId(row.hardwareId) === expectedId);
    const mac = normalizeMac(savedMatch?.mac);
    if (!mac) return false;
    try {
      const result = await api.wakeDevice(mac, this.host || savedMatch?.host || null);
      return result.sent > 0;
    } catch {
      return false;
    }
  }

  /// Returns true when the saved row at this address belongs to a different
  /// device than the one now connected.
  rememberCurrentDevice(): boolean {
    if (!this.host) return false;
    const result = rememberDevice(this.host, this.connectPort, this.connectedDevice);
    if (result.mismatch) this.identityNote = "A different device is now at this address.";
    return result.mismatch;
  }

  reset(): void {
    if (this.connectedDevice) this.deviceEpoch += 1;
    this.connectedDevice = null;
    this.host = "";
    this.connectPort = 5555;
    this.liveness = "idle";
    this.setReconnectFailure("");
    this.clearDeviceData();
  }

  /// After a connect or silent redial settles: keep `deviceEpoch` only when
  /// the live TV is verifiably the one that was there before.
  private settleDevice(previousSerial: string, previousId: string | undefined, mismatch: boolean): void {
    const device = this.connectedDevice;
    const id = normalizeHardwareId(device?.properties?.serial_number);
    const same = !mismatch && device !== null && device.serial === previousSerial && previousId !== undefined && id === previousId;
    if (!same) this.deviceEpoch += 1;
  }

  private resetHealthRead(keepReading = false): void {
    ++this.healthGeneration;
    if (!keepReading) {
      this.health = null;
      this.healthLoaded = false;
    }
    this.healthLoading = false;
    this.healthError = "";
  }

  private clearDeviceData(): void {
    this.resetHealthRead();
    this.refreshingAfterRecovery = false;
    ++this.bloatGeneration;
    this.bloatConnectionGeneration = 0;
    this.bloatCount = 0;
    this.bloatTotal = 0;
    this.bloatLoaded = false;
    this.bloatLoading = false;
    this.bloatError = "";
  }

  /// After a connect that didn't replace the connection: live if the backend
  /// still holds the previous TV, lost (keeping its profile) if it was
  /// evicted, idle if there was none.
  private async restoreCurrentLiveness(generation: number): Promise<void> {
    try {
      const listed = await this.refreshDevices(generation);
      if (generation !== this.connectionGeneration) return;
      this.liveness = listed ? "live" : this.connectedDevice ? "lost" : "idle";
    } catch {
      if (generation !== this.connectionGeneration) return;
      this.liveness = this.connectedDevice ? "lost" : "idle";
    }
  }

  // ---- Liveness ----

  /// Cheap probe. When the TV stops answering we try one silent reconnect to
  /// the same TV the user chose; only if that fails do we flip to 'lost' and
  /// show the reconnect banner.
  async checkLiveness(): Promise<void> {
    if (!this.connectedDevice) return;
    if (this.liveness !== "live") return;
    const generation = this.connectionGeneration;
    let alive = false;
    try {
      alive = (await api.wirelessStatus()).connected;
    } catch {
      alive = false;
    }
    // A newer connect/disconnect owns the state now; this probe is history.
    if (generation !== this.connectionGeneration || !this.connectedDevice) return;
    if (alive) {
      this.liveness = "live";
      return;
    }
    await this.recoverOrMarkLost();
  }

  /// A settled change of the phone's default network (lib/networkWatch.ts).
  /// A live session is probed. A lost one gets one more silent redial once a
  /// network is back, because its first redial usually ran while there was no
  /// route to the TV; a loss alone never spends one.
  async onNetworkChange(reason: unknown): Promise<void> {
    if (!this.connectedDevice) return;
    if (this.liveness !== "lost") return this.checkLiveness();
    if (reason === "lost" || this.reconnectIdentityChanged) return;
    this.recoveryAttempted = false;
    await this.recoverOrMarkLost();
  }

  /// One automatic reconnect to the current host. Concurrent callers share the
  /// same attempt. Resolves true when the connection is live again.
  async recoverOrMarkLost(): Promise<boolean> {
    if (!this.connectedDevice || !this.host) return false;
    if (this.recovering?.generation === this.connectionGeneration) return this.recovering.promise;
    if (this.liveness === "connecting" || this.recoveryAttempted) return false;
    this.recoveryAttempted = true;
    const generation = this.nextGeneration();
    const promise = (async () => {
      this.liveness = "reconnecting";
      const lostSerial = this.serial;
      const lostId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
      try {
        let targetHost = this.host;
        let targetPort = this.connectPort;
        let result = await api.wirelessConnect(targetHost, targetPort, generation, lostId, true);
        if (generation !== this.connectionGeneration) return false;
        if (!result.ok && !result.identity_mismatch && lostId) {
          const found = await this.rediscoverSavedEndpoint(lostId, targetHost, targetPort, generation);
          if (generation !== this.connectionGeneration) return false;
          if (found) {
            targetHost = found.host;
            targetPort = found.port;
            result = await api.wirelessConnect(targetHost, targetPort, generation, lostId, true);
            if (generation !== this.connectionGeneration) return false;
          }
        }
        if (!result.ok) this.recordReconnectFailure(result);
        if (result.identity_mismatch) this.deviceEpoch += 1;
        if (result.ok) {
          const live = await this.deviceAtEndpoint(targetHost, targetPort);
          if (generation !== this.connectionGeneration) return false;
          if (live) {
            const refusal = lostId ? identityFailure(lostId, live) : "";
            if (refusal) {
              if (await this.rejectConnection(generation)) {
                this.setReconnectFailure(refusal, !!normalizeHardwareId(live.properties?.serial_number));
              }
              return false;
            }
            this.host = targetHost;
            this.connectPort = targetPort;
            this.connectedDevice = live;
            // A silent recovery redials the same host:port, exactly like an
            // explicit reconnect -- so it needs the same identity check before
            // being trusted as live. Without it, a different id-less TV that
            // took over this address mid-session would be silently treated as
            // "the" saved TV reconnecting (#154).
            const mismatch = this.rememberCurrentDevice();
            const recoveredId = normalizeHardwareId(this.connectedDevice?.properties?.serial_number);
            if (recoveredId) void this.readMacOnce(recoveredId, this.connectedDevice.serial, targetHost);
            // Cached stats describe the TV that was lost; another TV at this
            // address must not show them as its own.
            if (mismatch || recoveredId !== lostId) {
              this.clearDeviceData();
            } else {
              // Even on the same TV a late reading belongs to the lost socket.
              // If the refresh itself keeps dropping the connection, let Retry
              // start the next read instead of redialling indefinitely.
              const interrupted = this.refreshingAfterRecovery && (this.healthLoading || !!this.healthError);
              // Only a verified TV can keep its last reading during the refresh.
              this.resetHealthRead(!!lostId && !interrupted);
              this.refreshingAfterRecovery = true;
              if (interrupted) {
                this.healthLoaded = true;
                this.healthError = "The connection dropped while reading TV stats.";
              }
            }
            this.settleDevice(lostSerial, lostId, mismatch);
            this.liveness = "live";
            this.setReconnectFailure("");
            this.recoveryAttempted = false;
            return true;
          }
        }
      } catch {
        // fall through to lost
      }
      if (generation === this.connectionGeneration) this.liveness = "lost";
      return false;
    })();
    const recovery = { generation, promise };
    this.recovering = recovery;
    try {
      return await promise;
    } finally {
      if (this.recovering === recovery) this.recovering = null;
    }
  }

  /// Drop the connection to a TV that was just told to reboot. A TV usually
  /// drops the socket as it goes down, which starts a silent redial and moves
  /// `generation`, so this is keyed on the TV (serial and `deviceEpoch`): a
  /// newer session on another TV is never disconnected.
  async finishReboot(target: { serial: string; epoch: number }): Promise<boolean> {
    if (target.serial !== this.serial || target.epoch !== this.deviceEpoch) return false;
    return this.disconnect();
  }

  // ---- Entitlement ----

  async loadEntitlement(): Promise<void> {
    try {
      this.entitlement = await api.getEntitlement();
    } catch {
      // Leave as-is (defaults to free) if the command fails.
    }
    if (!this.isPro) await this.loadFreeDisable();
  }

  async loadFreeDisable(): Promise<void> {
    try {
      const status = await api.freeDisableStatus();
      if (
        status &&
        typeof status === "object" &&
        typeof status.remaining === "number" &&
        Number.isFinite(status.remaining) &&
        typeof status.limit === "number" &&
        Number.isFinite(status.limit)
      ) {
        this.freeDisablesRemaining = Math.max(0, Math.floor(status.remaining));
        this.freeDisablesLimit = Math.max(0, Math.floor(status.limit));
        this.freeDisableLoaded = true;
      }
    } catch {
      // Fail closed: leave remaining at its last known safe value (0 on startup).
    }
  }

  async activatePro(key: string): Promise<Entitlement> {
    this.entitlement = await api.activateLicense(key);
    return this.entitlement;
  }

  // ---- Shared health cache ----

  async loadHealth(force = false): Promise<void> {
    // Only a load for the current device can make another one redundant. A
    // load whose device vanished mid-flight is history and must not block.
    if (this.healthLoading && this.healthLoadingSerial === this.serial) return;
    if (this.healthLoaded && !force) {
      // Recovery refreshes even a successful cached reading once. A failed
      // recovery refresh waits for an explicit retry.
      if (this.refreshingAfterRecovery && this.healthError) return;
      if (!this.refreshingAfterRecovery && !this.healthError) return;
    }
    if (!this.serial) return;
    const serial = this.serial;
    const generation = ++this.healthGeneration;
    this.healthLoadingSerial = serial;
    this.healthLoading = true;
    this.healthError = "";
    try {
      const health = await api.healthReport(serial);
      if (generation !== this.healthGeneration || serial !== this.serial) return;
      this.refreshingAfterRecovery = false;
      this.health = health;
    } catch (e) {
      if (generation !== this.healthGeneration || serial !== this.serial) return;
      this.healthError = String(e);
    } finally {
      if (generation === this.healthGeneration) {
        this.healthLoading = false;
        if (serial === this.serial) this.healthLoaded = true;
      }
    }
  }

  /// Mark health stale after a mutating action (trim, reboot, enable/disable)
  /// without clearing the on-screen data — the next visit refetches.
  invalidateHealth(): void {
    this.healthLoaded = false;
  }

  /// Count enabled and installed recommended apps for the connected device.
  /// Every requested package must have a valid state before either count is
  /// published; incomplete reads are unavailable, never a successful zero.
  async loadBloat(force = false): Promise<void> {
    if (this.bloatLoading && this.bloatConnectionGeneration === this.generation) return;
    if (this.bloatLoaded && !force && this.bloatError === "") return;
    if (!this.connectedDevice) return;
    const serial = this.serial;
    const deviceType = this.connectedDevice.device_type;
    const connectionGeneration = this.generation;
    const request = ++this.bloatGeneration;
    this.bloatConnectionGeneration = connectionGeneration;
    this.bloatLoading = true;
    this.bloatError = "";
    try {
      const catalog = await api.appListForDevice(deviceType);
      const defaults = catalog.filter((a) => a.default_optimize);
      let enabled = 0;
      let installed = 0;
      if (defaults.length > 0) {
        const packages = defaults.map((entry) => entry.package);
        const states = await api.packageStates(
          serial,
          packages,
        );
        const complete = packages.every((pkg) => {
          if (!Object.prototype.hasOwnProperty.call(states, pkg)) return false;
          const state = states[pkg];
          return state === "enabled" || state === "disabled" || state === "missing";
        });
        if (!complete) throw new Error("Couldn't read status for all recommended apps. Try again.");
        enabled = packages.filter((pkg) => states[pkg] === "enabled").length;
        installed = packages.filter(
          (pkg) => states[pkg] === "enabled" || states[pkg] === "disabled",
        ).length;
      }
      if (
        request !== this.bloatGeneration ||
        connectionGeneration !== this.generation ||
        serial !== this.serial
      ) return;
      this.bloatCount = enabled;
      this.bloatTotal = installed;
    } catch (e) {
      if (
        request !== this.bloatGeneration ||
        connectionGeneration !== this.generation ||
        serial !== this.serial
      ) return;
      this.bloatError = String(e);
    } finally {
      // A load abandoned by a reconnect still has to release the flag, or the
      // card says "Checking…" forever with Retry hidden. Only a newer load
      // owns it.
      if (request === this.bloatGeneration) {
        this.bloatLoading = false;
        if (connectionGeneration === this.generation && serial === this.serial) this.bloatLoaded = true;
      }
    }
  }

  /// After a mutation that changes installed/enabled state (disable/enable/
  /// uninstall/optimize), drop both caches so the next screen visit refetches.
  invalidateAll(): void {
    this.healthLoaded = false;
    this.bloatLoaded = false;
  }
}

export const session = new Session();
