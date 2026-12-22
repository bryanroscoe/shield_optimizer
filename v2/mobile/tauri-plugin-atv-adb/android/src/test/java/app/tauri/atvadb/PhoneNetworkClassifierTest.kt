package app.tauri.atvadb

import app.tauri.atvadb.PhoneNetworkClassifier.TRANSPORT_CELLULAR
import app.tauri.atvadb.PhoneNetworkClassifier.TRANSPORT_ETHERNET
import app.tauri.atvadb.PhoneNetworkClassifier.TRANSPORT_WIFI
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneNetworkClassifierTest {
  private val cell = NetworkSnapshot(setOf(TRANSPORT_CELLULAR))
  private val wifi = NetworkSnapshot(setOf(TRANSPORT_WIFI))
  private val ethernet = NetworkSnapshot(setOf(TRANSPORT_ETHERNET))
  private val vpnOverCell = NetworkSnapshot(setOf(TRANSPORT_CELLULAR, 4))
  private val bluetooth = NetworkSnapshot(setOf(2))
  private val cellOnly = setOf(TRANSPORT_CELLULAR)

  private fun classify(
    networks: Collection<NetworkSnapshot>?,
    default: Set<Int>? = cellOnly,
    hasDefault: Boolean = default != null,
    otherLocal: Boolean? = false,
  ) = PhoneNetworkClassifier.classify(networks, default, hasDefault, otherLocal)

  @Test fun mobileDataAloneIsCellularOnly() {
    assertEquals(PhoneNetwork.CELLULAR_ONLY, classify(listOf(cell)))
    assertEquals("two SIMs are still mobile data", PhoneNetwork.CELLULAR_ONLY, classify(listOf(cell, cell)))
  }

  @Test fun wifiWithMobileDataIsLocal() {
    assertEquals(PhoneNetwork.LOCAL, classify(listOf(cell, wifi)))
    assertEquals("Wi-Fi without internet, mobile data default", PhoneNetwork.LOCAL, classify(listOf(wifi, cell), default = cellOnly))
    assertEquals(PhoneNetwork.LOCAL, classify(listOf(ethernet), default = setOf(TRANSPORT_ETHERNET)))
  }

  @Test fun aVpnOrOtherTransportIsNeverCalledCellularOnly() {
    assertEquals(PhoneNetwork.OTHER, classify(listOf(cell, vpnOverCell), default = setOf(TRANSPORT_CELLULAR, 4)))
    assertEquals(PhoneNetwork.OTHER, classify(listOf(cell, bluetooth)))
  }

  @Test fun noNetworkIsOfflineButAnUnreplayedDefaultIsUnknown() {
    assertEquals(PhoneNetwork.OFFLINE, classify(emptyList(), default = null))
    assertEquals(PhoneNetwork.UNKNOWN, classify(emptyList(), default = cellOnly))
    assertEquals("a tether with no upstream", PhoneNetwork.UNKNOWN, classify(emptyList(), default = null, otherLocal = true))
  }

  @Test fun anythingUnreadableOrInconsistentIsUnknown() {
    assertEquals(PhoneNetwork.UNKNOWN, classify(null))
    assertEquals(PhoneNetwork.UNKNOWN, classify(listOf(cell), otherLocal = null))
    assertEquals(PhoneNetwork.UNKNOWN, classify(listOf(cell), default = null))
    assertEquals(PhoneNetwork.UNKNOWN, classify(listOf(NetworkSnapshot(emptySet()), cell)))
    assertEquals("default is a network the callback can't see", PhoneNetwork.UNKNOWN, classify(listOf(cell), default = setOf(TRANSPORT_WIFI)))
  }

  @Test fun aHotspotOrTetherOnMobileDataKeepsTheWarningOff() {
    assertEquals(PhoneNetwork.UNKNOWN, classify(listOf(cell), otherLocal = true))
  }

  @Test fun localAddresses() {
    fun v4(vararg b: Int) = b.map { it.toByte() }.toByteArray()
    assertTrue(PhoneNetworkClassifier.isLocalAddress(v4(192, 168, 43, 1)))
    assertTrue(PhoneNetworkClassifier.isLocalAddress(v4(10, 0, 0, 1)))
    assertTrue(PhoneNetworkClassifier.isLocalAddress(v4(172, 20, 1, 1)))
    assertTrue(PhoneNetworkClassifier.isLocalAddress(v4(169, 254, 3, 9)))
    assertFalse(PhoneNetworkClassifier.isLocalAddress(v4(172, 32, 1, 1)))
    assertFalse("clat", PhoneNetworkClassifier.isLocalAddress(v4(192, 0, 0, 4)))
    assertFalse(PhoneNetworkClassifier.isLocalAddress(v4(100, 64, 1, 2)))
    val ula = ByteArray(16).also { it[0] = 0xfd.toByte() }
    val linkLocal6 = ByteArray(16).also { it[0] = 0xfe.toByte(); it[1] = 0x80.toByte() }
    val global6 = ByteArray(16).also { it[0] = 0x26; it[1] = 0x07 }
    assertTrue(PhoneNetworkClassifier.isLocalAddress(ula))
    assertFalse(PhoneNetworkClassifier.isLocalAddress(linkLocal6))
    assertFalse(PhoneNetworkClassifier.isLocalAddress(global6))
  }

  @Test fun onlyInterfacesOutsideTheNetworksCount() {
    val carrierNat = listOf(byteArrayOf(10, 44, 3, 9))
    val clat = listOf(byteArrayOf(192.toByte(), 0, 0, 4))
    val hotspot = listOf(byteArrayOf(192.toByte(), 168.toByte(), 43, 1))
    val owned = setOf("rmnet_data0")
    assertFalse(PhoneNetworkClassifier.hasOtherLocalInterface(mapOf("rmnet_data0" to carrierNat), owned))
    assertFalse(PhoneNetworkClassifier.hasOtherLocalInterface(mapOf("v4-rmnet_data0" to carrierNat), owned))
    assertFalse(PhoneNetworkClassifier.hasOtherLocalInterface(mapOf("v4-rmnet_data1" to clat), owned))
    assertTrue(PhoneNetworkClassifier.hasOtherLocalInterface(mapOf("rmnet_data0" to carrierNat, "wlan1" to hotspot), owned))
  }

  @Test fun localSubnetsMasksWifiAndDropsWhenVpnOrTetherPresent() {
    fun v4(vararg b: Int) = b.map { it.toByte() }.toByteArray()
    val wifiHome = NetworkSnapshot(
      setOf(TRANSPORT_WIFI),
      listOf(
        SubnetAddress(v4(192, 168, 1, 42), 24),
        SubnetAddress(v4(127, 0, 0, 1), 8),
        SubnetAddress(v4(10, 42, 7, 99), 16),
      ),
    )
    val cellWithSubnet = NetworkSnapshot(
      setOf(TRANSPORT_CELLULAR),
      listOf(SubnetAddress(v4(100, 64, 1, 5), 24)),
    )
    val snapshot = PhoneNetworkClassifier.classifySnapshot(
      listOf(cellWithSubnet, wifiHome),
      defaultTransports = setOf(TRANSPORT_WIFI),
      hasDefault = true,
      otherLocalInterface = false,
    )
    assertEquals(PhoneNetwork.LOCAL, snapshot.state)
    assertEquals(listOf("10.42.0.0/16", "192.168.1.0/24"), snapshot.localSubnets)

    val withVpn = PhoneNetworkClassifier.classifySnapshot(
      listOf(wifiHome, vpnOverCell),
      defaultTransports = setOf(TRANSPORT_WIFI, 4),
      hasDefault = true,
      otherLocalInterface = false,
    )
    assertEquals(PhoneNetwork.LOCAL, withVpn.state)
    assertEquals(emptyList<String>(), withVpn.localSubnets)

    val withTether = PhoneNetworkClassifier.classifySnapshot(
      listOf(wifiHome),
      defaultTransports = setOf(TRANSPORT_WIFI),
      hasDefault = true,
      otherLocalInterface = true,
    )
    assertEquals(emptyList<String>(), withTether.localSubnets)

    fun subnetsWith(networks: List<NetworkSnapshot>, defaultTransports: Set<Int>?) =
      PhoneNetworkClassifier.classifySnapshot(
        networks,
        defaultTransports,
        hasDefault = true,
        otherLocalInterface = false,
      ).localSubnets
    val vpnDefaultNotListedYet = subnetsWith(listOf(wifiHome), setOf(TRANSPORT_WIFI, 4))
    assertEquals(emptyList<String>(), vpnDefaultNotListedYet)
    val unreadableDefault = subnetsWith(listOf(wifiHome), null)
    assertEquals(emptyList<String>(), unreadableDefault)
    val ethernetLinkNotReadYet =
      subnetsWith(listOf(wifiHome, NetworkSnapshot(setOf(TRANSPORT_ETHERNET))), setOf(TRANSPORT_WIFI))
    assertEquals(emptyList<String>(), ethernetLinkNotReadYet)
  }

  @Test fun formatSubnetCidrMasksBitsAndRejectsDegenerateAndLinkLocal() {
    fun v4(vararg b: Int) = b.map { it.toByte() }.toByteArray()
    assertEquals("192.168.1.0/24", PhoneNetworkClassifier.formatSubnetCidr(v4(192, 168, 1, 77), 24))
    assertEquals("10.0.0.0/20", PhoneNetworkClassifier.formatSubnetCidr(v4(10, 0, 15, 200), 20))
    assertEquals(null, PhoneNetworkClassifier.formatSubnetCidr(v4(192, 168, 1, 77), 32))
    assertEquals(null, PhoneNetworkClassifier.formatSubnetCidr(v4(192, 168, 1, 77), 0))
    assertEquals(null, PhoneNetworkClassifier.formatSubnetCidr(v4(127, 0, 0, 1), 8))
    val linkLocal6 = ByteArray(16).also { it[0] = 0xfe.toByte(); it[1] = 0x80.toByte(); it[15] = 1 }
    assertEquals(null, PhoneNetworkClassifier.formatSubnetCidr(linkLocal6, 64))
    val ula6 = ByteArray(16).also { it[0] = 0xfd.toByte(); it[1] = 0x12; it[7] = 0x34; it[15] = 0x99.toByte() }
    assertEquals("fd12:0:0:34:0:0:0:0/64", PhoneNetworkClassifier.formatSubnetCidr(ula6, 64))
  }
}
