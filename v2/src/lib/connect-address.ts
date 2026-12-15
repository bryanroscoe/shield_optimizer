/// A bare IPv6 address (`fd00::1`, `fe80::1%17`): more than one colon and no
/// brackets, so none of its colons starts a port.
function isBareIpv6(address: string): boolean {
  return !address.startsWith("[") && (address.match(/:/g) ?? []).length > 1;
}

/// The adb transport key `adb connect <address>` registers: a bare host
/// gets the backend's `:5555` default, and a bare IPv6 host its brackets.
export function connectKey(address: string): string {
  const a = address.trim();
  if (a.startsWith("[")) return /\]:\d+$/.test(a) ? a : `${a}:5555`;
  if (isBareIpv6(a)) return `[${a}]:5555`;
  return /:\d+$/.test(a) ? a : `${a}:5555`;
}

/// Whether the address names its port. An IPv6 address needs brackets for
/// one: the last group of `fd00::1` is not a port.
export function explicitConnectPort(address: string): boolean {
  const port = address.startsWith("[")
    ? /^\[[^\]]+\]:(\d+)$/.exec(address)?.[1]
    : /^[^:\s]+:(\d+)$/.exec(address)?.[1];
  return port !== undefined && Number(port) > 0 && Number(port) <= 65535;
}
