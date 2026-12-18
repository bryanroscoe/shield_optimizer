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
}
