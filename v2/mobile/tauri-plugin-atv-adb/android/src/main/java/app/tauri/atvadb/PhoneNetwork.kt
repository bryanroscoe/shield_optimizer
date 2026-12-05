package app.tauri.atvadb

/**
 * What the phone's networks say about reaching a TV on the local network. [state] is what the
 * app sees. Only [CELLULAR_ONLY] warns; every other state claims nothing.
 */
internal enum class PhoneNetwork(val state: String) {
  /** Every network the phone has is mobile data, and nothing else looks like a local network. */
  CELLULAR_ONLY("cellular_only"),

  /** Wi-Fi or Ethernet is connected (mobile data may be too). */
  LOCAL("local"),

  /** A VPN, Bluetooth, USB or another non-mobile network is there; it may reach the TV. */
  OTHER("other"),

  /** The phone has no network at all. */
  OFFLINE("offline"),

  /** Unreadable, still settling, or something that doesn't add up. */
  UNKNOWN("unknown"),
}

/** One network the phone has: its transports (NetworkCapabilities.TRANSPORT_* values). */
internal data class NetworkSnapshot(val transports: Set<Int>)

/**
 * Pure decision behind the cellular-only warning, so it runs as a JVM test. It only says
 * [PhoneNetwork.CELLULAR_ONLY] when every piece of evidence agrees: there is a default network,
 * it and every other network are mobile data alone, and no interface outside those networks
 * carries a private address (a hotspot or USB tether the TV may share). Anything it can't read
 * or doesn't recognize keeps the warning off.
 */
internal object PhoneNetworkClassifier {
  // NetworkCapabilities.TRANSPORT_* (stable public constants).
  const val TRANSPORT_CELLULAR = 0
  const val TRANSPORT_WIFI = 1
  const val TRANSPORT_ETHERNET = 3

  /**
   * @param networks every network the callback currently tracks, or null when unreadable.
   * @param defaultTransports transports of the default network; null when there is none.
   * @param hasDefault whether ConnectivityManager reports a default network at all.
   * @param otherLocalInterface true when an interface outside [networks] has a private
   *   address, null when interfaces couldn't be read.
   */
  fun classify(
    networks: Collection<NetworkSnapshot>?,
    defaultTransports: Set<Int>?,
    hasDefault: Boolean,
    otherLocalInterface: Boolean?,
  ): PhoneNetwork {
    if (networks == null) return PhoneNetwork.UNKNOWN
    if (networks.isEmpty()) {
      // A default network the callback hasn't replayed yet is not "offline".
      return if (hasDefault || otherLocalInterface != false) PhoneNetwork.UNKNOWN else PhoneNetwork.OFFLINE
    }
    if (networks.any { it.transports.isEmpty() }) return PhoneNetwork.UNKNOWN
    if (networks.any { TRANSPORT_WIFI in it.transports || TRANSPORT_ETHERNET in it.transports }) {
      return PhoneNetwork.LOCAL
    }
    if (networks.any { it.transports != setOf(TRANSPORT_CELLULAR) }) return PhoneNetwork.OTHER
    if (!hasDefault || defaultTransports != setOf(TRANSPORT_CELLULAR)) return PhoneNetwork.UNKNOWN
    if (otherLocalInterface != false) return PhoneNetwork.UNKNOWN
    return PhoneNetwork.CELLULAR_ONLY
  }

  /**
   * Whether an address could belong to a local network a TV shares: private IPv4 (RFC 1918),
   * IPv4 link-local, or an IPv6 unique local address. Raw bytes, so it runs as a JVM test.
   */
  fun isLocalAddress(bytes: ByteArray): Boolean {
    if (bytes.size == 4) {
      val a = bytes[0].toInt() and 0xff
      val b = bytes[1].toInt() and 0xff
      return a == 10 ||
        (a == 172 && b in 16..31) ||
        (a == 192 && b == 168) ||
        (a == 169 && b == 254)
    }
    if (bytes.size == 16) return (bytes[0].toInt() and 0xfe) == 0xfc
    return false
  }

  /**
   * An interface outside the tracked networks that has a local address. The 464XLAT clat
   * interface (`v4-<iface>`) belongs to its network, so it never counts.
   */
  fun hasOtherLocalInterface(
    interfaces: Map<String, List<ByteArray>>,
    networkInterfaces: Set<String>,
  ): Boolean = interfaces.any { (name, addresses) ->
    val owned = name in networkInterfaces ||
      (name.startsWith("v4-") && name.removePrefix("v4-") in networkInterfaces)
    !owned && addresses.any(::isLocalAddress)
  }
}
