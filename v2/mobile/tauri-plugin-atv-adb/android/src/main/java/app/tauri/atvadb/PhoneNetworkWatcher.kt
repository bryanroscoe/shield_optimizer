package app.tauri.atvadb

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.util.Log
import java.net.NetworkInterface

/**
 * Tracks every network the phone has (VPNs included) so the app can warn when the phone is on
 * mobile data alone and can't reach a TV on the local network. Needs only ACCESS_NETWORK_STATE:
 * transports and interface names, never the Wi-Fi name or location.
 *
 * Process-wide for the same reason as [NetworkWatcher]: one registration, newest receiver.
 */
internal object PhoneNetworkWatcher {
  private var manager: ConnectivityManager? = null
  private var callback: ConnectivityManager.NetworkCallback? = null
  private var onChange: ((PhoneNetworkSnapshot) -> Unit)? = null
  private val transports = HashMap<Network, Set<Int>>()
  private val interfaces = HashMap<Network, String>()
  private val subnets = HashMap<Network, List<SubnetAddress>>()
  private var last: PhoneNetworkSnapshot? = null

  /** Replaces any earlier watch. [onChange] gets each new snapshot, never a repeat. */
  @Synchronized fun start(context: Context, onChange: (PhoneNetworkSnapshot) -> Unit) {
    stopLocked()
    val cm = context.applicationContext.getSystemService(ConnectivityManager::class.java)
      ?: throw IllegalStateException("ConnectivityManager is unavailable")
    val cb = object : ConnectivityManager.NetworkCallback() {
      // Android 7 doesn't always follow onAvailable with the capabilities; read them once.
      override fun onAvailable(network: Network) = update(this) {
        if (network !in transports) cm.getNetworkCapabilities(network)?.let { transports[network] = transportsOf(it) }
        if (network !in interfaces || network !in subnets) {
          cm.getLinkProperties(network)?.let { lp ->
            lp.interfaceName?.let { interfaces[network] = it }
            subnets[network] = subnetsOf(lp)
          }
        }
      }
      override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) =
        update(this) { transports[network] = transportsOf(caps) }
      override fun onLinkPropertiesChanged(network: Network, lp: LinkProperties) = update(this) {
        val name = lp.interfaceName
        if (name != null) interfaces[network] = name else interfaces.remove(network)
        subnets[network] = subnetsOf(lp)
      }
      override fun onLost(network: Network) = update(this) {
        transports.remove(network)
        interfaces.remove(network)
        subnets.remove(network)
      }
    }
    // The default request leaves VPNs out; a VPN may be how the phone reaches the TV.
    val request = NetworkRequest.Builder()
      .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
      .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
      .build()
    this.onChange = onChange
    manager = cm
    callback = cb
    last = null
    cm.registerNetworkCallback(request, cb)
  }

  /**
   * The state now, read fresh: a hotspot or USB tether can start without a network callback.
   * Unknown until the watch is running, since there is no list of networks to trust.
   */
  @Synchronized fun current(): PhoneNetworkSnapshot {
    val cm = manager ?: return PhoneNetworkSnapshot(PhoneNetwork.UNKNOWN)
    return classifyLocked(cm)
  }

  /** Applies a callback's change; one from a replaced registration is dropped. */
  private fun update(owner: ConnectivityManager.NetworkCallback, change: () -> Unit) {
    val (snapshot, receiver) = synchronized(this) {
      if (callback !== owner) return
      change()
      val cm = manager ?: return
      val next = classifyLocked(cm)
      if (next == last) return
      last = next
      next to onChange
    }
    // These run on ConnectivityManager's thread, where an exception would crash the app.
    runCatching { receiver?.invoke(snapshot) }.onFailure { Log.w(TAG, "phone network delivery failed", it) }
  }

  private fun classifyLocked(cm: ConnectivityManager): PhoneNetworkSnapshot = runCatching {
    val active = cm.activeNetwork
    val snapshots = transports.map { (network, tr) ->
      NetworkSnapshot(tr, subnets[network].orEmpty())
    }
    PhoneNetworkClassifier.classifySnapshot(
      snapshots,
      active?.let { cm.getNetworkCapabilities(it) }?.let(::transportsOf),
      active != null,
      otherLocalInterface(interfaces.values.toSet()),
    )
  }.getOrElse {
    Log.w(TAG, "phone network unreadable", it)
    PhoneNetworkSnapshot(PhoneNetwork.UNKNOWN)
  }

  private fun transportsOf(caps: NetworkCapabilities): Set<Int> =
    (0..15).filter(caps::hasTransport).toSet()

  private fun subnetsOf(lp: LinkProperties): List<SubnetAddress> =
    lp.linkAddresses.mapNotNull { link ->
      val bytes = link.address?.address ?: return@mapNotNull null
      SubnetAddress(bytes, link.prefixLength)
    }

  /** Null when interfaces can't be read, which keeps the warning off. */
  private fun otherLocalInterface(owned: Set<String>): Boolean? = runCatching {
    val found = HashMap<String, List<ByteArray>>()
    NetworkInterface.getNetworkInterfaces()?.toList().orEmpty().forEach { iface ->
      if (iface.isUp && !iface.isLoopback) {
        found[iface.name] = iface.inetAddresses.toList().map { it.address }
      }
    }
    PhoneNetworkClassifier.hasOtherLocalInterface(found, owned)
  }.getOrNull()

  private fun stopLocked() {
    val cb = callback ?: return
    runCatching { manager?.unregisterNetworkCallback(cb) }
      .onFailure { Log.w(TAG, "phone network callback unregister failed", it) }
    callback = null
    manager = null
    onChange = null
    transports.clear()
    interfaces.clear()
    subnets.clear()
  }
}
