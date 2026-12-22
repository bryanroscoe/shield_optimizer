package app.tauri.atvadb

import java.net.InetAddress

/**
 * What the phone's networks say about reaching a TV on the local network. [state] is what the
 * app sees.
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

/** One address on a network: raw address bytes (4 for IPv4, 16 for IPv6) and CIDR prefix length. */
internal class SubnetAddress(val bytes: ByteArray, val prefixLength: Int)

/** One network the phone has: its transports (NetworkCapabilities.TRANSPORT_* values) and link subnets. */
internal data class NetworkSnapshot(
  val transports: Set<Int>,
  val subnets: List<SubnetAddress> = emptyList(),
)

/** Classified network state plus masked local Wi-Fi/Ethernet CIDRs (empty unless unambiguously local). */
internal data class PhoneNetworkSnapshot(
  val state: PhoneNetwork,
  val localSubnets: List<String> = emptyList(),
)

/**
 * Pure decision behind the cellular-only warning and local-subnet reporting, so it runs as a JVM
 * test. It only says [PhoneNetwork.CELLULAR_ONLY] when every piece of evidence agrees: there is a
 * default network, it and every other network are mobile data alone, and no interface outside
 * those networks carries a private address (a hotspot or USB tether the TV may share). Anything it
 * can't read or doesn't recognize keeps the warning off.
 */
internal object PhoneNetworkClassifier {
  // NetworkCapabilities.TRANSPORT_* (stable public constants).
  const val TRANSPORT_CELLULAR = 0
  const val TRANSPORT_WIFI = 1
  const val TRANSPORT_ETHERNET = 3
  private val DIRECT_TRANSPORTS = setOf(TRANSPORT_CELLULAR, TRANSPORT_WIFI, TRANSPORT_ETHERNET)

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
   * Masked CIDRs for active Wi-Fi/Ethernet links, used only as a post-failure hint when a TV's
   * last IP falls outside them. Empty whenever a VPN, Bluetooth, USB, hotspot, tether, or
   * unreadable interface could route to another subnet. The default network counts even before
   * the callback has listed it.
   */
  fun localSubnets(
    state: PhoneNetwork,
    networks: Collection<NetworkSnapshot>?,
    defaultTransports: Set<Int>?,
    hasDefault: Boolean,
    otherLocalInterface: Boolean?,
  ): List<String> {
    if (state != PhoneNetwork.LOCAL || networks == null || otherLocalInterface != false) {
      return emptyList()
    }
    if (hasDefault && defaultTransports == null) return emptyList()
    val transportSets = networks.map { it.transports } + listOf(defaultTransports.orEmpty())
    if (transportSets.any { transports -> transports.any { it !in DIRECT_TRANSPORTS } }) {
      return emptyList()
    }
    val localNetworks =
      networks.filter { TRANSPORT_WIFI in it.transports || TRANSPORT_ETHERNET in it.transports }
    if (localNetworks.any { it.subnets.isEmpty() }) return emptyList()
    val cidrs = LinkedHashSet<String>()
    for (net in localNetworks) {
      for (subnet in net.subnets) {
        formatSubnetCidr(subnet.bytes, subnet.prefixLength)?.let(cidrs::add)
      }
    }
    return cidrs.sorted()
  }

  fun classifySnapshot(
    networks: Collection<NetworkSnapshot>?,
    defaultTransports: Set<Int>?,
    hasDefault: Boolean,
    otherLocalInterface: Boolean?,
  ): PhoneNetworkSnapshot {
    val state = classify(networks, defaultTransports, hasDefault, otherLocalInterface)
    return PhoneNetworkSnapshot(state, localSubnets(state, networks, defaultTransports, hasDefault, otherLocalInterface))
  }

  /**
   * Masks an address to its network prefix and formats `"<network>/<prefix>"`. Returns null for
   * loopback, IPv6 link-local, or degenerate prefix lengths so only meaningful LAN CIDRs leave
   * the plugin (and host IP bits are never included).
   */
  fun formatSubnetCidr(bytes: ByteArray, prefixLength: Int): String? {
    if (bytes.all { it.toInt() == 0 }) return null
    when (bytes.size) {
      4 -> {
        if (prefixLength !in 1..31) return null
        val first = bytes[0].toInt() and 0xff
        if (first == 127) return null
      }
      16 -> {
        if (prefixLength !in 1..127) return null
        val isLoopback = (0..14).all { bytes[it].toInt() == 0 } && bytes[15].toInt() == 1
        if (isLoopback) return null
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        if (b0 == 0xfe && (b1 and 0xc0) == 0x80) return null
      }
      else -> return null
    }
    val masked = ByteArray(bytes.size)
    var remaining = prefixLength
    for (i in bytes.indices) {
      if (remaining >= 8) {
        masked[i] = bytes[i]
        remaining -= 8
      } else if (remaining > 0) {
        val mask = (0xff shl (8 - remaining)) and 0xff
        masked[i] = ((bytes[i].toInt() and 0xff) and mask).toByte()
        remaining = 0
      } else {
        masked[i] = 0
      }
    }
    val host = runCatching { InetAddress.getByAddress(masked).hostAddress }.getOrNull() ?: return null
    return "$host/$prefixLength"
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
